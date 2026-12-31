use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Snow {}

    #[glib::object_subclass]
    impl ObjectSubclass for Snow {
        const NAME: &'static str = "PaplSnow";
        type Type = super::Snow;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Snow {
        fn constructed(&self) {
            self.parent_constructed();
            // Keep PaplSnow as an inert hidden placeholder so 144 Hz mobile scrolling
            // never runs the 100-sample-per-pixel GLSL shader every frame.
            self.obj().set_visible(false);
        }
    }

    impl WidgetImpl for Snow {}
}

glib::wrapper! {
    pub struct Snow(ObjectSubclass<imp::Snow>)
        @extends gtk::Widget;
}
