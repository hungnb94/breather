//! Picture themes: the file is read and scaled down off the main thread, then
//! handed to the layer that waits for it.

use std::path::Path;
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
use objc2_io_surface::IOSurfaceRef;
use objc2_quartz_core::{CALayer, kCAGravityResizeAspect, kCAGravityResizeAspectFill};

use super::loads::{Content, Loaded, Loads};
use super::stage::hosting_view;
use super::surface;

/// The most pixels for a point of the screen. At the 2 of a Retina screen one
/// picture would take more memory than the rest of the app.
const SHARPEST: f64 = 1.0;

pub enum Image {
    Shared(CFRetained<IOSurfaceRef>),
    Own(CFRetained<CGImage>),
}

// SAFETY: neither changes after it is made, and retaining and releasing them
// are safe from every thread.
unsafe impl Send for Image {}

impl Image {
    fn new(picture: CFRetained<CGImage>) -> Self {
        surface::shared(&picture).map_or(Self::Own(picture), Self::Shared)
    }

    /// What a layer takes as its contents.
    fn contents(&self) -> &AnyObject {
        let object: *const AnyObject = match self {
            Self::Shared(surface) => CFRetained::as_ptr(surface).as_ptr().cast(),
            Self::Own(image) => CFRetained::as_ptr(image).as_ptr().cast(),
        };
        // SAFETY: both are objects, which live as long as `self`.
        unsafe { &*object }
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
        let scale = scale.min(SHARPEST);
        let pixels = (frame.size.width * scale, frame.size.height * scale);
        let reporter = loads.reporter();
        let ticket = reporter.ticket();
        let path = path.to_owned();
        thread::spawn(move || {
            reporter.send(Content::Picture(decode(&path, pixels, fit).map(Image::new)))
        });
        (view, Self { ticket, layer })
    }

    pub fn take(&self, loaded: &Loaded) -> Arrival {
        if loaded.ticket != self.ticket {
            return Arrival::Other;
        }
        let Content::Picture(Some(image)) = &loaded.content else {
            return Arrival::Failed;
        };
        // SAFETY: a layer takes both kinds of picture as its contents.
        unsafe { self.layer.setContents(Some(image.contents())) };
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
fn decode(path: &Path, screen: (f64, f64), fit: PictureFit) -> Option<CFRetained<CGImage>> {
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
    unsafe { source.thumbnail_at_index(0, Some(options.as_opaque())) }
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

    fn size(image: &CGImage) -> (usize, usize) {
        (CGImage::width(Some(image)), CGImage::height(Some(image)))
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
    fn a_shared_picture_has_the_pixels_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("red.png");
        std::fs::write(&path, PNG).unwrap();
        let picture = decode(&path, (8.0, 4.0), PictureFit::Whole).unwrap();

        let Image::Shared(surface) = Image::new(picture) else {
            panic!("the picture is not shared");
        };

        assert_eq!((surface.width(), surface.height()), (8, 4));
        // SAFETY: nothing writes to the surface, which has at least a pixel.
        let first = unsafe { surface.base_address().cast::<[u8; 4]>().read() };
        let [blue, green, red, alpha] = first;
        assert_eq!((blue, green, alpha), (0, 0, 255));
        assert!(red > 250, "{red}");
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
