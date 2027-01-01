//! Picture themes: the file is read and scaled down off the main thread, then
//! handed to the layer that waits for it.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use breather_core::theme::library::PictureFit;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL,
};
use objc2_core_graphics::CGImage;
use objc2_foundation::NSRect;
use objc2_image_io::{
    CGImageSource, kCGImagePropertyOrientation, kCGImagePropertyPixelHeight,
    kCGImagePropertyPixelWidth, kCGImageSourceCreateThumbnailFromImageAlways,
    kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceShouldCacheImmediately,
    kCGImageSourceThumbnailMaxPixelSize,
};
use objc2_quartz_core::{CALayer, kCAGravityResizeAspect, kCAGravityResizeAspectFill};

use super::stage::hosting_view;
use crate::system;

/// Posted on the main thread when a picture was read, or could not be.
pub const PICTURE_DECODED: &str = "io.github.hungnb94.breather.pictureDecoded";

pub struct Image(CFRetained<CGImage>);

// SAFETY: a `CGImage` never changes after it is made, and retaining and
// releasing one are safe from every thread.
unsafe impl Send for Image {}

/// The picture for the ticket; `None` when the file cannot be shown.
pub struct Decoded {
    ticket: u64,
    image: Option<Image>,
}

/// The pictures being read for the screens that wait for them.
pub struct Loads {
    sender: Sender<Decoded>,
    decoded: Receiver<Decoded>,
    last: Cell<u64>,
}

impl Default for Loads {
    fn default() -> Self {
        let (sender, decoded) = mpsc::channel();
        Self {
            sender,
            decoded,
            last: Cell::new(0),
        }
    }
}

impl Loads {
    /// Reads `path` for a screen of `pixels` and returns the ticket that its
    /// result carries.
    fn start(&self, path: PathBuf, pixels: (f64, f64), fit: PictureFit) -> u64 {
        let ticket = self.last.get() + 1;
        self.last.set(ticket);
        let sender = self.sender.clone();
        thread::spawn(move || {
            let image = decode(&path, pixels, fit);
            if sender.send(Decoded { ticket, image }).is_ok() {
                system::post_on_main(PICTURE_DECODED);
            }
        });
        ticket
    }

    pub fn finished(&self) -> impl Iterator<Item = Decoded> {
        self.decoded.try_iter()
    }
}

/// A layer that waits for its picture.
pub struct Picture {
    ticket: u64,
    layer: Retained<CALayer>,
}

/// What a result means to a waiting picture.
pub enum Arrival {
    /// It is for another screen.
    Other,
    Shown,
    Failed,
}

impl Picture {
    /// A view that fills `frame` and stays empty until the picture is there.
    pub fn new(
        path: &Path,
        fit: PictureFit,
        frame: NSRect,
        scale: f64,
        loads: &Loads,
        mtm: MainThreadMarker,
    ) -> (Retained<NSView>, Self) {
        let (view, layer) = hosting_view(frame.size, mtm);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        // SAFETY: the names are constants that Core Animation initialises
        // before any code of the process runs.
        let gravity = unsafe {
            match fit {
                PictureFit::Whole => kCAGravityResizeAspect,
                PictureFit::Fill => kCAGravityResizeAspectFill,
            }
        };
        layer.setContentsGravity(gravity);
        layer.setMasksToBounds(true);
        let pixels = (frame.size.width * scale, frame.size.height * scale);
        let ticket = loads.start(path.to_owned(), pixels, fit);
        (view, Self { ticket, layer })
    }

    pub fn take(&self, decoded: &Decoded) -> Arrival {
        if decoded.ticket != self.ticket {
            return Arrival::Other;
        }
        let Some(Image(image)) = &decoded.image else {
            return Arrival::Failed;
        };
        let image: &CGImage = image;
        // SAFETY: a `CGImage` is an object that a layer takes as its contents.
        unsafe {
            let object = &*std::ptr::from_ref(image).cast::<AnyObject>();
            self.layer.setContents(Some(object));
        }
        Arrival::Shown
    }
}

/// The longer side, in pixels, that a picture of `image` pixels needs on a
/// screen of `screen` pixels. A picture is never made larger.
fn longest_side(image: (f64, f64), screen: (f64, f64), fit: PictureFit) -> f64 {
    let across = screen.0 / image.0;
    let down = screen.1 / image.1;
    let scale = match fit {
        PictureFit::Whole => across.min(down),
        PictureFit::Fill => across.max(down),
    };
    (image.0.max(image.1) * scale.min(1.0)).ceil().max(1.0)
}

/// The width and height of the picture as it is to be seen.
fn pixel_size(source: &CGImageSource) -> Option<(f64, f64)> {
    // SAFETY: no options are given, and the properties are a dictionary with
    // text keys.
    let properties = unsafe { source.properties_at_index(0, None) }?;
    // SAFETY: as above; the values are objects of any kind.
    let properties = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    let number = |key| {
        let value = properties.get(key)?;
        value.downcast::<CFNumber>().ok()?.as_cgfloat()
    };
    // SAFETY: the keys are constants that ImageIO initialises before any code
    // of the process runs.
    let (width, height, turned) = unsafe {
        (
            number(kCGImagePropertyPixelWidth)?,
            number(kCGImagePropertyPixelHeight)?,
            // From 5 on the picture lies on its side.
            number(kCGImagePropertyOrientation).is_some_and(|orientation| orientation >= 5.0),
        )
    };
    Some(if turned {
        (height, width)
    } else {
        (width, height)
    })
}

/// The picture turned upright and scaled for the screen. `None` for a file
/// that is missing or is no picture.
fn decode(path: &Path, screen: (f64, f64), fit: PictureFit) -> Option<Image> {
    let url = CFURL::from_file_path(path)?;
    // SAFETY: no options are given.
    let source = unsafe { CGImageSource::with_url(&url, None) }?;
    let longest = CFNumber::new_cgfloat(longest_side(pixel_size(&source)?, screen, fit));
    let yes: &CFType = CFBoolean::new(true);
    // SAFETY: the keys are constants that ImageIO initialises before any code
    // of the process runs.
    let keys = unsafe {
        [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceShouldCacheImmediately,
            kCGImageSourceThumbnailMaxPixelSize,
        ]
    };
    let values: [&CFType; 4] = [yes, yes, yes, &longest];
    let options = CFDictionary::from_slices(&keys, &values);
    // SAFETY: every option has the type that ImageIO documents for it.
    unsafe { source.thumbnail_at_index(0, Some(options.as_opaque())) }.map(Image)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 8 by 4 pixels, all red.
    const PNG: [u8; 74] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00, 0x00, 0x3c,
        0xaf, 0xe9, 0xa7, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xf8,
        0xcf, 0xc0, 0x80, 0x15, 0x31, 0x50, 0x4f, 0x02, 0x00, 0x5a, 0x5e, 0x1f, 0xe1, 0x0d, 0x76,
        0xd8, 0xe3, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    fn size(image: &Image) -> (usize, usize) {
        (
            CGImage::width(Some(&image.0)),
            CGImage::height(Some(&image.0)),
        )
    }

    #[test]
    fn a_picture_is_read_no_larger_than_the_screen_needs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("red.png");
        std::fs::write(&path, PNG).unwrap();
        let read = |screen, fit| size(&decode(&path, screen, fit).unwrap());

        assert_eq!(read((4.0, 4.0), PictureFit::Whole), (4, 2));
        assert_eq!(read((4.0, 4.0), PictureFit::Fill), (8, 4));
        assert_eq!(read((100.0, 100.0), PictureFit::Fill), (8, 4));
    }

    #[test]
    fn a_missing_or_damaged_file_gives_no_picture() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.png");
        let screen = (100.0, 100.0);

        assert!(decode(&path, screen, PictureFit::Whole).is_none());
        std::fs::write(&path, b"not a picture").unwrap();
        assert!(decode(&path, screen, PictureFit::Whole).is_none());
    }

    #[test]
    fn filling_keeps_the_short_side_and_fitting_the_long_one() {
        let portrait = (3000.0, 4000.0);
        let screen = (1600.0, 1000.0);

        assert_eq!(longest_side(portrait, screen, PictureFit::Whole), 1000.0);
        assert_eq!(longest_side(portrait, screen, PictureFit::Fill), 2134.0);
    }
}
