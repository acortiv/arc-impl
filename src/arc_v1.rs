use std::{
    ops::Deref,
    ptr::NonNull,
    sync::atomic::{AtomicUsize, Ordering, fence},
};

struct ArcData<T> {
    ref_count: AtomicUsize,
    data: T,
}

pub struct Arc<T> {
    ptr: NonNull<ArcData<T>>,
}

impl<T> Arc<T> {
    pub fn new(data: T) -> Arc<T> {
        Arc {
            ptr: NonNull::from(Box::leak(Box::new(ArcData {
                ref_count: AtomicUsize::new(1),
                data,
            }))),
        }
    }

    /// The returned mutable reference inherits the lifetimme of the argument,
    /// meaning that nothing can use the original Arc as long as the returned &mut T is still around,
    /// allowing for safe mutatuion.
    pub fn get_mut(arc: &mut Self) -> Option<&mut T> {
        if arc.data().ref_count.load(Ordering::Relaxed) == 1 {
            fence(Ordering::Acquire);
            // Safety: Nothing else can access the data,
            // since there's only one Arc,
            // to which we have exclusive access
            unsafe { Some(&mut arc.ptr.as_mut().data) }
        } else {
            None
        }
    }

    fn data(&self) -> &ArcData<T> {
        unsafe { self.ptr.as_ref() }
    }
}

// Sending an Arc<T> across threads results in a T object being shared, requiring T to
// be Sync. Similarly, sending an Arc<T> across threads could result in another thread
// dropping that T, effectively transferring it to the other thread, requiring
// T to be Send.  The exact same holds for Sync, since a shared &Arc<T> can be cloned into
// a new Arc<T>.
unsafe impl<T: Send + Sync> Send for Arc<T> {}
unsafe impl<T: Send + Sync> Sync for Arc<T> {}

impl<T> Deref for Arc<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.data().data
    }
}

impl<T> Clone for Arc<T> {
    fn clone(&self) -> Self {
        if self.data().ref_count.fetch_add(1, Ordering::Relaxed) > usize::MAX / 2 {
            std::process::abort();
        }
        Arc { ptr: self.ptr }
    }
}

impl<T> Drop for Arc<T> {
    fn drop(&mut self) {
        if self.data().ref_count.fetch_sub(1, Ordering::Release) == 1 {
            fence(Ordering::Acquire);
            unsafe {
                drop(Box::from_raw(self.ptr.as_ptr()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test() {
        static NUM_DROPS: AtomicUsize = AtomicUsize::new(0);

        struct DetectDrop;

        impl Drop for DetectDrop {
            fn drop(&mut self) {
                NUM_DROPS.fetch_add(1, Ordering::Relaxed);
            }
        }

        // Create two Arcs sharing an object containing a
        // string and a DetectDrop, to derecr when it's dropped
        let x = Arc::new(("hello", DetectDrop));
        let y = x.clone();

        // Send x to another thread, and use it there
        let t = std::thread::spawn(move || {
            assert_eq!(x.0, "hello");
        });

        // In parallel, y should still be usable here
        assert_eq!(y.0, "hello");

        // Wait for the thread to finish
        t.join().unwrap();

        // One Arc, x, should be dropped by now.
        // We still have u, so the object shouldn't have been dropped yet
        assert_eq!(NUM_DROPS.load(Ordering::Relaxed), 0);

        // Drop the remaining 'Arc'
        drop(y);

        // Now that y is dropped too, the object should've been dropped
        assert_eq!(NUM_DROPS.load(Ordering::Relaxed), 1);
    }
}
