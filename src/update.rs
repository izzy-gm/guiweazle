//! App updates. On a Mac, Sparkle finds, checks and installs new versions and
//! shows its own windows. The framework is loaded while running, so `cargo run`
//! and other systems work without it.

pub const RELEASES: &str = "https://github.com/izzy-gm/guiweazle/releases/latest";

#[cfg(target_os = "macos")]
pub use mac::Updater;
#[cfg(not(target_os = "macos"))]
pub use none::Updater;

#[cfg(target_os = "macos")]
mod mac {
    use block2::{Block, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, NSObject};
    use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSMenuItem};
    use objc2_foundation::{ns_string, NSBundle, NSString};
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Ivars {
        busy: Cell<bool>,
        restart: RefCell<Option<RcBlock<dyn Fn()>>>,
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and Delegate has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "GUIWeazleUpdaterDelegate"]
        #[ivars = Ivars]
        struct Delegate;

        impl Delegate {
            /// Restarting in the middle of a disk would spoil the job, so it waits.
            #[unsafe(method(updater:shouldPostponeRelaunchForUpdate:untilInvokingBlock:))]
            fn postpone(&self, _updater: &AnyObject, _item: &AnyObject, restart: &Block<dyn Fn()>) -> bool {
                let busy = self.ivars().busy.get();
                if busy {
                    *self.ivars().restart.borrow_mut() = Some(restart.copy());
                }
                busy
            }
        }
    );

    pub struct Updater {
        controller: Retained<AnyObject>,
        delegate: Retained<Delegate>,
    }

    impl Updater {
        /// Starts daily checks. Gives nothing for builds without Sparkle or a signing key.
        pub fn start() -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let main = NSBundle::mainBundle();
            let key = main.objectForInfoDictionaryKey(ns_string!("SUPublicEDKey"))?.downcast::<NSString>().ok()?;
            if key.is_empty() {
                return None;
            }
            let path = main.privateFrameworksPath()?.stringByAppendingString(ns_string!("/Sparkle.framework"));
            let bundle = NSBundle::bundleWithPath(&path)?;
            // SAFETY: Sparkle is part of this app and covered by its signature.
            if !unsafe { bundle.load() } {
                eprintln!("Sparkle could not be loaded, so updates are off.");
                return None;
            }
            let class = AnyClass::get(c"SPUStandardUpdaterController")?;
            let delegate = Delegate::alloc(mtm).set_ivars(Ivars::default());
            // SAFETY: this is NSObject's plain initializer.
            let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
            // SAFETY: the signature matches SPUStandardUpdaterController.h, and this is the main thread.
            let controller: Retained<AnyObject> = unsafe {
                let new: objc2::rc::Allocated<AnyObject> = msg_send![class, alloc];
                msg_send![new, initWithStartingUpdater: true, updaterDelegate: &*delegate, userDriverDelegate: None::<&AnyObject>]
            };
            let u = Updater { controller, delegate };
            u.add_menu_item(mtm);
            Some(u)
        }

        /// Puts "Check for Updates…" under "About GUIWeazle", where Mac apps have it.
        fn add_menu_item(&self, mtm: MainThreadMarker) {
            let Some(menu) = NSApplication::sharedApplication(mtm).mainMenu().and_then(|m| m.itemAtIndex(0)).and_then(|i| i.submenu()) else { return };
            // SAFETY: the controller implements checkForUpdates: and lives as long as the app.
            unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), ns_string!("Check for Updates…"), Some(sel!(checkForUpdates:)), ns_string!(""));
                item.setTarget(Some(&self.controller));
                menu.insertItem_atIndex(&item, 1);
            }
        }

        fn updater(&self) -> Retained<AnyObject> {
            // SAFETY: a plain property of the controller.
            unsafe { msg_send![&*self.controller, updater] }
        }

        pub fn check(&self) {
            // SAFETY: an action that accepts no sender.
            unsafe { msg_send![&*self.controller, checkForUpdates: None::<&AnyObject>] }
        }

        pub fn automatic(&self) -> bool {
            // SAFETY: a BOOL property.
            unsafe { msg_send![&*self.updater(), automaticallyChecksForUpdates] }
        }

        pub fn set_automatic(&self, on: bool) {
            // SAFETY: a BOOL property, stored by Sparkle.
            unsafe { msg_send![&*self.updater(), setAutomaticallyChecksForUpdates: on] }
        }

        /// Tells the updater whether a disk job is running.
        pub fn set_busy(&self, busy: bool) {
            self.delegate.ivars().busy.set(busy);
            if !busy {
                let restart = self.delegate.ivars().restart.take();
                if let Some(r) = restart {
                    r.call(());
                }
            }
        }

        /// An update is ready and will be installed when the current job ends.
        pub fn waiting(&self) -> bool {
            self.delegate.ivars().restart.borrow().is_some()
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod none {
    /// Updates are only built in on the Mac. Never created elsewhere.
    pub enum Updater {}

    impl Updater {
        pub fn start() -> Option<Self> {
            None
        }
        pub fn check(&self) {}
        pub fn automatic(&self) -> bool {
            false
        }
        pub fn set_automatic(&self, _: bool) {}
        pub fn set_busy(&self, _: bool) {}
        pub fn waiting(&self) -> bool {
            false
        }
    }
}
