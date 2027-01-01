//! A web view that is locked down, for the page of a theme.

use std::cell::Cell;
use std::path::{Component, Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use objc2_foundation::{
    NSError, NSHTTPURLResponse, NSObject, NSObjectProtocol, NSRect, NSString, NSTimer, NSURL,
    NSURLRequest, ns_string,
};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKContentRuleList, WKContentRuleListStore, WKFrameInfo,
    WKMediaCaptureType, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy, WKPermissionDecision,
    WKSecurityOrigin, WKUIDelegate, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};

use super::loads::{Content, Loaded, Loads, Reporter};
use super::picture::Arrival;
use crate::system::timer::{self, Repeat};

/// How long a page may take, from the moment its screen opens.
const PATIENCE: Duration = Duration::from_secs(5);
/// What `NSURLErrorDomain` says of a load that another one replaced.
const LOAD_REPLACED: isize = -999;

/// No page learns where the Mac is.
const NO_LOCATION: &str = "Object.defineProperty(Navigator.prototype, 'geolocation', \
    { get: () => undefined, configurable: false });";
/// A second layer under Lockdown Mode, as a worker never runs it.
const NO_PEERS: &str = "\
for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'WebTransport']) {
    Object.defineProperty(window, name, { value: undefined, writable: false, configurable: false });
}";

/// What a page may reach.
#[derive(Debug, Clone)]
pub enum Source {
    /// A page on this Mac, which may read its folder only.
    Folder { folder: PathBuf, file: String },
    /// A web page, by its https address.
    Site(String),
}

impl Source {
    /// Whether the page, or a frame in it, may go to this address.
    fn allows(&self, scheme: &str, path: &str) -> bool {
        match self {
            Self::Folder { folder, .. } => {
                let path = Path::new(path);
                scheme.eq_ignore_ascii_case("file")
                    && path.starts_with(folder)
                    && !path.components().any(|part| part == Component::ParentDir)
            }
            Self::Site(_) => scheme.eq_ignore_ascii_case("https"),
        }
    }

    /// Whether the page runs in Lockdown Mode. The content rules do not see
    /// WebTransport or WebRTC, and no script reaches into a worker.
    fn locks_down(&self) -> bool {
        matches!(self, Self::Folder { .. })
    }

    /// The name and the text of the content rules. A rule's filter has no
    /// alternation, so each scheme has its own.
    fn rules(&self) -> (&'static str, &'static str) {
        match self {
            Self::Folder { .. } => (
                "breather-local",
                r#"[{"trigger":{"url-filter":"^https?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^wss?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^ftp://"},"action":{"type":"block"}}]"#,
            ),
            Self::Site(_) => (
                "breather-site",
                r#"[{"trigger":{"url-filter":"^http://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^ws://"},"action":{"type":"block"}}]"#,
            ),
        }
    }

    /// What runs in every frame before the page's own scripts.
    fn scripts(&self) -> &'static [&'static str] {
        match self {
            Self::Folder { .. } => &[NO_LOCATION, NO_PEERS],
            Self::Site(_) => &[NO_LOCATION],
        }
    }
}

/// Whether a response is no page to show: an error, or a file to save.
fn refused_response(status: Option<isize>, disposition: Option<&str>, can_show: bool) -> bool {
    let attached = disposition.is_some_and(|value| {
        value
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("attachment")
    });
    status.is_some_and(|status| status >= 400) || attached || !can_show
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Waiting,
    Shown,
    Failed,
}

impl Outcome {
    /// What the page comes to when it loaded, or could not. A page that was
    /// shown can still fail; one that failed stays failed.
    fn after(self, loaded: bool) -> Option<Self> {
        match (self, loaded) {
            (Self::Waiting, true) => Some(Self::Shown),
            (Self::Waiting | Self::Shown, false) => Some(Self::Failed),
            (Self::Shown | Self::Failed, true) | (Self::Failed, false) => None,
        }
    }
}

/// What the callbacks of one page share. They hold it weakly, so that none of
/// them keeps a closed page alive.
struct Load {
    view: Retained<PageView>,
    source: Source,
    reporter: Reporter,
    outcome: Cell<Outcome>,
}

impl Load {
    fn finish(&self, loaded: bool) {
        if let Some(outcome) = self.outcome.get().after(loaded) {
            self.outcome.set(outcome);
            self.reporter.send(Content::Page { shown: loaded });
        }
    }

    /// A failure on the way, which says nothing about a page already shown.
    fn fail_to_load(&self) {
        if self.outcome.get() == Outcome::Waiting {
            self.finish(false);
        }
    }

    /// Loads the page, which `rules` now guard.
    fn start(&self, rules: &WKContentRuleList) {
        // SAFETY: the view's own content controller takes the compiled rules.
        unsafe {
            self.view
                .configuration()
                .userContentController()
                .addContentRuleList(rules);
        }
        match &self.source {
            Source::Site(address) => {
                let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) else {
                    self.finish(false);
                    return;
                };
                // SAFETY: the request is a plain one for the address.
                unsafe {
                    self.view.loadRequest(&NSURLRequest::requestWithURL(&url));
                }
            }
            Source::Folder { folder, file } => {
                let url = |path: &Path, is_folder| {
                    let path = NSString::from_str(path.to_str()?);
                    Some(NSURL::fileURLWithPath_isDirectory(&path, is_folder))
                };
                let (Some(page), Some(folder)) =
                    (url(&folder.join(file), false), url(folder, true))
                else {
                    self.finish(false);
                    return;
                };
                // SAFETY: both are file URLs.
                unsafe {
                    self.view
                        .loadFileURL_allowingReadAccessToURL(&page, &folder);
                }
            }
        }
    }
}

define_class!(
    // SAFETY: `WKWebView` may be subclassed and `PageView` does not implement
    // `Drop`.
    #[unsafe(super(WKWebView))]
    #[thread_kind = MainThreadOnly]
    struct PageView;

    impl PageView {
        // The keyboard stays with the break screen.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            false
        }
    }
);

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `PageDelegate`
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Weak<Load>]
    struct PageDelegate;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for PageDelegate {}

    // SAFETY: the signatures match the protocol's.
    unsafe impl WKNavigationDelegate for PageDelegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_action(
            &self,
            _view: &WKWebView,
            action: &WKNavigationAction,
            decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let allowed = self.ivars().upgrade().is_some_and(|load| {
                // SAFETY: WebKit passes a live action.
                let (request, download) =
                    unsafe { (action.request(), action.shouldPerformDownload()) };
                let Some(url) = request.URL() else {
                    return false;
                };
                let text = |part: Option<Retained<NSString>>| {
                    part.map(|part| part.to_string()).unwrap_or_default()
                };
                !download && load.source.allows(&text(url.scheme()), &text(url.path()))
            });
            decide.call((if allowed {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _view: &WKWebView,
            answer: &WKNavigationResponse,
            decide: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            // SAFETY: WebKit passes a live response.
            let (response, can_show, main_frame) = unsafe {
                (
                    answer.response(),
                    answer.canShowMIMEType(),
                    answer.isForMainFrame(),
                )
            };
            let http = response.downcast_ref::<NSHTTPURLResponse>();
            let disposition = http
                .and_then(|http| http.valueForHTTPHeaderField(ns_string!("Content-Disposition")))
                .map(|value| value.to_string());
            let status = http.map(NSHTTPURLResponse::statusCode);
            let refused = refused_response(status, disposition.as_deref(), can_show);
            decide.call((if refused {
                WKNavigationResponsePolicy::Cancel
            } else {
                WKNavigationResponsePolicy::Allow
            },));
            if refused
                && main_frame
                && let Some(load) = self.ivars().upgrade()
            {
                load.fail_to_load();
            }
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>) {
            if let Some(load) = self.ivars().upgrade() {
                load.finish(true);
            }
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail_provisional(
            &self,
            _view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            self.failed(error);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn did_fail(
            &self,
            _view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            self.failed(error);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn process_ended(&self, _view: &WKWebView) {
            if let Some(load) = self.ivars().upgrade() {
                load.finish(false);
            }
        }
    }

    // SAFETY: the signatures match the protocol's.
    unsafe impl WKUIDelegate for PageDelegate {
        // No new window is ever opened.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn new_window(
            &self,
            _view: &WKWebView,
            _configuration: &WKWebViewConfiguration,
            _action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            None
        }

        // Without an answer here WebKit would ask the user.
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn capture_asked(
            &self,
            _view: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _kind: WKMediaCaptureType,
            decide: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decide.call((WKPermissionDecision::Deny,));
        }

        #[unsafe(method(webView:requestDeviceOrientationAndMotionPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        fn motion_asked(
            &self,
            _view: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            decide: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decide.call((WKPermissionDecision::Deny,));
        }
    }
);

impl PageDelegate {
    fn failed(&self, error: &NSError) {
        if error.code() != LOAD_REPLACED
            && let Some(load) = self.ivars().upgrade()
        {
            load.fail_to_load();
        }
    }
}

/// A new view with no memory of earlier ones: nothing is stored, and no script
/// opens a window or plays a sound by itself.
fn locked_view(frame: NSRect, source: &Source, mtm: MainThreadMarker) -> Retained<PageView> {
    // SAFETY: a new configuration is set up before a view copies it.
    let configuration = unsafe {
        let configuration = WKWebViewConfiguration::new(mtm);
        configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        configuration
            .preferences()
            .setJavaScriptCanOpenWindowsAutomatically(false);
        configuration.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::All);
        if source.locks_down() {
            configuration
                .defaultWebpagePreferences()
                .setLockdownModeEnabled(true);
        }
        for script in source.scripts() {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm),
                &NSString::from_str(script),
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
            );
            configuration.userContentController().addUserScript(&script);
        }
        configuration
    };
    let this = PageView::alloc(mtm).set_ivars(());
    // SAFETY: the signature is that of `WKWebView`'s initialiser.
    unsafe { msg_send![super(this), initWithFrame: frame, configuration: &*configuration] }
}

/// Has the content rules of `source` compiled into `folder`, then loads the
/// page. Without them the page is not loaded.
fn compile_and_start(load: &Rc<Load>, folder: &Path, mtm: MainThreadMarker) {
    let store = folder.to_str().and_then(|folder| {
        let folder = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(folder), true);
        // SAFETY: the URL is that of a folder of the app.
        unsafe { WKContentRuleListStore::storeWithURL(Some(&folder), mtm) }
    });
    let Some(store) = store else {
        load.finish(false);
        return;
    };
    let waiting = Rc::downgrade(load);
    let compiled = RcBlock::new(move |rules: *mut WKContentRuleList, error: *mut NSError| {
        let Some(load) = waiting.upgrade() else {
            return;
        };
        // SAFETY: WebKit passes a valid object or null, which lives during the
        // call.
        match unsafe { rules.as_ref() } {
            Some(rules) => load.start(rules),
            None => {
                // SAFETY: as above.
                if let Some(error) = unsafe { error.as_ref() } {
                    eprintln!(
                        "the rules of a web theme did not compile: {}",
                        error.localizedDescription()
                    );
                }
                load.finish(false);
            }
        }
    });
    let (name, rules) = load.source.rules();
    // SAFETY: the block is copied by WebKit and called on the main thread.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str(name)),
            Some(&NSString::from_str(rules)),
            Some(&compiled),
        );
    }
}

/// The page of one screen. Dropping it stops the load and releases the view.
pub struct WebPage {
    ticket: u64,
    load: Rc<Load>,
    /// The view holds its delegates weakly.
    _delegate: Retained<PageDelegate>,
    timeout: Retained<NSTimer>,
}

impl WebPage {
    /// A page that fills `frame` and stays unseen until it has loaded.
    pub fn new(source: Source, frame: NSRect, loads: &Loads, mtm: MainThreadMarker) -> Self {
        let view = locked_view(frame, &source, mtm);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view.setAlphaValue(0.0);
        let reporter = loads.reporter();
        let ticket = reporter.ticket();
        let load = Rc::new(Load {
            view,
            source,
            reporter,
            outcome: Cell::new(Outcome::Waiting),
        });
        let this = PageDelegate::alloc(mtm).set_ivars(Rc::downgrade(&load));
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let delegate: Retained<PageDelegate> = unsafe { msg_send![super(this), init] };
        // SAFETY: the delegate lives as long as this page, which takes it off
        // the view before letting go.
        unsafe {
            load.view
                .setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            load.view
                .setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        }
        let waiting = Rc::downgrade(&load);
        let timeout = timer::schedule(mtm, PATIENCE, Repeat::Once, move |_| {
            if let Some(load) = waiting.upgrade() {
                load.fail_to_load();
            }
        });
        compile_and_start(&load, loads.web_rules(), mtm);
        Self {
            ticket,
            load,
            _delegate: delegate,
            timeout,
        }
    }

    pub fn view(&self) -> &NSView {
        &self.load.view
    }

    pub fn take(&self, loaded: &Loaded) -> Arrival {
        if loaded.ticket != self.ticket {
            return Arrival::Other;
        }
        match loaded.content {
            Content::Page { shown: true } => {
                self.load.view.setAlphaValue(1.0);
                Arrival::Shown
            }
            Content::Page { shown: false } => Arrival::Failed,
            Content::Picture(_) => Arrival::Other,
        }
    }
}

impl Drop for WebPage {
    fn drop(&mut self) {
        let view = &self.load.view;
        // The delegates come off first, so that nothing calls back from here.
        // SAFETY: taking a delegate off is always allowed.
        unsafe {
            view.setNavigationDelegate(None);
            view.setUIDelegate(None);
            view.stopLoading();
        }
        view.removeFromSuperview();
        self.timeout.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::ClassType;

    fn local() -> Source {
        Source::Folder {
            folder: PathBuf::from("/data/themes/u1/files-1"),
            file: "index.html".to_owned(),
        }
    }

    #[test]
    fn the_classes_match_what_webkit_declares() {
        // Registering a class checks every method against its protocol.
        let _ = (PageView::class(), PageDelegate::class());
    }

    #[test]
    fn a_local_page_goes_to_files_of_its_folder_only() {
        let allowed = |scheme, path| local().allows(scheme, path);

        assert!(allowed("file", "/data/themes/u1/files-1/index.html"));
        assert!(allowed("FILE", "/data/themes/u1/files-1/more/a.html"));
        for (scheme, path) in [
            ("file", "/data/themes/u1/theme.json"),
            ("file", "/data/themes/u1/files-10/index.html"),
            ("file", "/data/themes/u1/files-1/../theme.json"),
            ("https", "/data/themes/u1/files-1/index.html"),
            ("data", ""),
            ("about", ""),
        ] {
            assert!(!allowed(scheme, path), "{scheme} {path}");
        }
    }

    #[test]
    fn a_local_page_gets_no_network_rule_by_rule() {
        let (_, rules) = local().rules();

        for filter in ["^https?://", "^wss?://", "^ftp://"] {
            assert!(rules.contains(&format!("\"url-filter\":\"{filter}\"")));
        }
        assert_eq!(rules.matches("\"block\"").count(), 3);
        assert!(!rules.contains('|'));
        let scripts = local().scripts();
        assert!(scripts.iter().any(|s| s.contains("RTCPeerConnection")));
    }

    #[test]
    fn only_a_local_page_is_locked_down() {
        assert!(local().locks_down());
        assert!(!Source::Site("https://example.org/".to_owned()).locks_down());
    }

    #[test]
    fn a_web_page_stays_on_https_and_learns_no_location() {
        let site = Source::Site("https://example.org/".to_owned());

        assert!(site.allows("https", "/next"));
        for scheme in ["http", "file", "data", "ws", "about"] {
            assert!(!site.allows(scheme, ""), "{scheme}");
        }
        let (_, rules) = site.rules();
        for filter in ["^http://", "^ws://"] {
            assert!(rules.contains(&format!("\"url-filter\":\"{filter}\"")));
        }
        assert!(site.scripts().iter().any(|s| s.contains("geolocation")));
    }

    #[test]
    fn errors_downloads_and_unshowable_files_are_no_page() {
        assert!(!refused_response(None, None, true));
        assert!(!refused_response(Some(200), Some("inline"), true));
        assert!(refused_response(Some(404), None, true));
        assert!(refused_response(
            Some(200),
            Some(" Attachment; filename=a"),
            true
        ));
        assert!(refused_response(Some(200), None, false));
    }

    #[test]
    fn a_shown_page_can_still_fail_and_a_failed_one_stays_so() {
        assert_eq!(Outcome::Waiting.after(true), Some(Outcome::Shown));
        assert_eq!(Outcome::Waiting.after(false), Some(Outcome::Failed));
        assert_eq!(Outcome::Shown.after(false), Some(Outcome::Failed));
        assert_eq!(Outcome::Shown.after(true), None);
        assert_eq!(Outcome::Failed.after(true), None);
        assert_eq!(Outcome::Failed.after(false), None);
    }
}
