//! macOS 27.2 workaround for attached child windows jittering while dragged.
//!
//! AppKit updates a child window attached with `addChildWindow` at a low rate
//! and briefly snaps it back between updates while dragging on macOS 27.2.
//! Detach the settings window from its parent for the duration of the drag
//! and re-attach it once the mouse button is released.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use nsh_platform_macos::objc2::MainThreadMarker;
use nsh_platform_macos::objc2::rc::Retained;
use nsh_platform_macos::objc2::runtime::ProtocolObject;
use nsh_platform_macos::objc2_app_kit::{
    NSEvent, NSWindow, NSWindowOrderingMode, NSWindowWillMoveNotification,
};
use nsh_platform_macos::objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObjectProtocol, NSTimer,
};

struct State {
    window: Option<Retained<NSWindow>>,
    parent: Option<Retained<NSWindow>>,
    observer: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    timer: Option<Retained<NSTimer>>,
    detached: bool,
}

impl State {
    const fn new() -> Self {
        Self {
            window: None,
            parent: None,
            observer: None,
            timer: None,
            detached: false,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::new()) };
}

fn detach_for_drag() {
    let detached = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.detached {
            return false;
        }
        let (Some(window), Some(parent)) = (state.window.clone(), state.parent.clone()) else {
            return false;
        };
        parent.removeChildWindow(&window);
        state.detached = true;
        true
    });
    if !detached {
        return;
    }
    let block = RcBlock::new(|timer: NonNull<NSTimer>| {
        if NSEvent::pressedMouseButtons() & 1 != 0 {
            return;
        }
        reattach_to_parent();
        unsafe { timer.as_ref().invalidate() };
    });
    let timer =
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.016, true, &block) };
    STATE.with(|state| state.borrow_mut().timer = Some(timer));
}

fn reattach_to_parent() {
    let pair = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if !state.detached {
            return None;
        }
        state.detached = false;
        state.timer = None;
        let window = state.window.clone()?;
        let parent = state.parent.clone()?;
        Some((window, parent))
    });
    let Some((window, parent)) = pair else {
        return;
    };
    if window.isVisible() && parent.isVisible() {
        unsafe { parent.addChildWindow_ordered(&window, NSWindowOrderingMode::Above) };
    }
}

pub(crate) fn cleanup() {
    let (observer, timer) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.window = None;
        state.parent = None;
        state.detached = false;
        (state.observer.take(), state.timer.take())
    });
    if let Some(timer) = timer {
        timer.invalidate();
    }
    if let Some(observer) = observer {
        let center = NSNotificationCenter::defaultCenter();
        unsafe { center.removeObserver(observer.as_ref()) };
    }
}

pub(crate) fn install_for_settings_window() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = nsh_platform_macos::objc2_app_kit::NSApplication::sharedApplication(mtm);
    let settings = app.windows().iter().find_map(|window| {
        let parent = window.parentWindow()?;
        if window
            .downcast_ref::<nsh_platform_macos::objc2_app_kit::NSPanel>()
            .is_some()
        {
            return None;
        }
        Some((window, parent))
    });
    let Some((window, parent)) = settings else {
        return;
    };
    let same = STATE.with(|state| {
        state
            .borrow()
            .window
            .as_ref()
            .is_some_and(|current| std::ptr::eq(&**current, &*window))
    });
    if same {
        return;
    }
    cleanup();
    let block = RcBlock::new(|_: NonNull<NSNotification>| detach_for_drag());
    let center = NSNotificationCenter::defaultCenter();
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWindowWillMoveNotification),
            Some(&*window),
            None,
            &block,
        )
    };
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.window = Some(window);
        state.parent = Some(parent);
        state.observer = Some(observer);
    });
}
