use objc2::rc::Retained;

pub struct Shared<T: ?Sized>(pub Retained<T>);

unsafe impl<T: ?Sized> Send for Shared<T> {}
unsafe impl<T: ?Sized> Sync for Shared<T> {}

impl<T: ?Sized> Shared<T> {
    pub fn get(&self) -> &T {
        &self.0
    }
}

pub struct Sendable<T>(pub T);

unsafe impl<T> Send for Sendable<T> {}

impl<T> Sendable<T> {
    pub fn into_inner(self) -> T {
        self.0
    }
}
