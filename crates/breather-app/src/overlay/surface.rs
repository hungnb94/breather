//! A picture in memory that the app shares with the process that draws the
//! screen. A layer makes a second copy of a picture that is not.

use std::ffi::c_void;
use std::ptr;

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType, CGFloat};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGColorSpaceModel, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceColorSpace,
    kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};

const BYTES_PER_PIXEL: i32 = 4;
const BGRA: i32 = i32::from_be_bytes(*b"BGRA");

/// `None` for a picture whose colors are not plain RGB with 8 bits, or when
/// macOS gives no memory to share.
pub fn shared(image: &CGImage) -> Option<CFRetained<IOSurfaceRef>> {
    let space = CGImage::color_space(Some(image))?;
    if CGColorSpace::model(Some(&space)) != CGColorSpaceModel::RGB
        || CGImage::bits_per_component(Some(image)) > 8
    {
        return None;
    }
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let surface = empty(width, height)?;
    let colors = space.property_list()?;
    // SAFETY: the value is what Core Graphics gives for this key.
    unsafe { surface.set_value(kIOSurfaceColorSpace, &colors) };
    // SAFETY: a null seed is not written to.
    if unsafe { surface.lock(IOSurfaceLockOptions::empty(), ptr::null_mut()) } != 0 {
        return None;
    }
    let drawn = draw(image, &surface, width, height, &space);
    // SAFETY: as above, with the options of the lock.
    let unlocked = unsafe { surface.unlock(IOSurfaceLockOptions::empty(), ptr::null_mut()) };
    (drawn && unlocked == 0).then_some(surface)
}

fn empty(width: usize, height: usize) -> Option<CFRetained<IOSurfaceRef>> {
    let number = |value: i32| CFNumber::new_i32(value);
    let values = [
        number(i32::try_from(width).ok()?),
        number(i32::try_from(height).ok()?),
        number(BYTES_PER_PIXEL),
        number(BGRA),
    ];
    // SAFETY: the keys are constants that IOSurface initialises before any
    // code of the process runs.
    let keys: [&CFString; 4] = unsafe {
        [
            kIOSurfaceWidth,
            kIOSurfaceHeight,
            kIOSurfaceBytesPerElement,
            kIOSurfacePixelFormat,
        ]
    };
    let values: [&CFType; 4] = values.each_ref().map(|value| -> &CFType { value });
    let properties = CFDictionary::from_slices(&keys, &values);
    // SAFETY: every property has the type that IOSurface documents for it.
    unsafe { IOSurfaceRef::new(properties.as_opaque()) }
}

/// Call while `surface` is locked.
fn draw(
    image: &CGImage,
    surface: &IOSurfaceRef,
    width: usize,
    height: usize,
    space: &CGColorSpace,
) -> bool {
    let pixels: *mut c_void = surface.base_address().as_ptr();
    let format = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: the locked surface has `height` rows of the length it says, and
    // outlives the context, which ends with this function.
    let context = unsafe {
        CGBitmapContextCreate(
            pixels,
            width,
            height,
            8,
            surface.bytes_per_row(),
            Some(space),
            format,
        )
    };
    let Some(context) = context else {
        return false;
    };
    let size = NSSize::new(width as CGFloat, height as CGFloat);
    CGContext::draw_image(
        Some(&context),
        NSRect::new(NSPoint::ZERO, size),
        Some(image),
    );
    true
}
