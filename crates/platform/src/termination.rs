//! Route ordinary Dock quit requests to the UI without overriding an
//! existing delegate or vetoing logout, restart or system shutdown.
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, ffi, sel};
use objc2_foundation::NSAppleEventManager;
use std::sync::atomic::{AtomicBool, Ordering};

static REQUESTED: AtomicBool = AtomicBool::new(false);
static LEAVING: AtomicBool = AtomicBool::new(false);

pub fn requested() -> bool {
    REQUESTED.swap(false, Ordering::AcqRel)
}

pub fn allow_exit() {
    LEAVING.store(true, Ordering::Release);
}

type ShouldTerminate = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> usize;

extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: &AnyObject) -> usize {
    if LEAVING.load(Ordering::Acquire) {
        return 1;
    }
    let system = NSAppleEventManager::sharedAppleEventManager()
        .currentAppleEvent()
        .is_some_and(|event| {
            let reason = u32::from_be_bytes(*b"why?");
            event.eventID() == u32::from_be_bytes(*b"quit")
                && (event.paramDescriptorForKeyword(reason).is_some()
                    || event.attributeDescriptorForKeyword(reason).is_some())
        });
    if system {
        return 1;
    }
    REQUESTED.store(true, Ordering::Release);
    0
}

pub fn install() -> bool {
    let Some(_main) = MainThreadMarker::new() else {
        return false;
    };
    let Some(class) = AnyClass::get(c"GPUIApplicationDelegate") else {
        return false;
    };
    let selector = sel!(applicationShouldTerminate:);
    if class.instance_method(selector).is_some() {
        return false;
    }
    // SAFETY: GPUI 0.3 registers its own delegate at process startup. This
    // main-thread registration happens before it is instantiated. AppKit's
    // signature is NSUInteger (id, SEL, NSApplication *), Q@:@ on 64-bit
    // macOS. Neither object escapes. class_addMethod never replaces a method.
    unsafe {
        ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            selector,
            std::mem::transmute::<ShouldTerminate, Imp>(should_terminate),
            c"Q@:@".as_ptr(),
        )
        .as_bool()
    }
}
