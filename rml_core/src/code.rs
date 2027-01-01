//! The code of a binding or of a callback: the closures `rml!` writes, thousands in an
//! application.

use std::sync::Arc;

use crate::RmlEngine;

/// A closure called with the engine. One that captures nothing (almost all of those of
/// `rml!`, outside of the delegates) is a function pointer: no allocation, and no table of
/// methods in the binary for each.
pub(crate) enum Code<R> {
    Plain(fn(&mut RmlEngine) -> R),
    Boxed(Arc<dyn Call<R>>),
}

/// A trait of its own rather than `dyn Fn`: the table of a `dyn Fn` also holds `call_mut` and
/// `call_once`, a copy of each closure that is never called.
pub(crate) trait Call<R>: Send + Sync {
    fn call(&self, engine: &mut RmlEngine) -> R;
}

impl<R, F: Fn(&mut RmlEngine) -> R + Send + Sync> Call<R> for F {
    fn call(&self, engine: &mut RmlEngine) -> R {
        self(engine)
    }
}

impl<R: 'static> Code<R> {
    /// Generic over each closure: kept to the choice of its form.
    pub(crate) fn new<F>(f: F) -> Self
    where
        F: Fn(&mut RmlEngine) -> R + Send + Sync + 'static,
    {
        if const { size_of::<F>() == 0 && !std::mem::needs_drop::<F>() } {
            Code::Plain(|engine| {
                // SAFETY: `F` has no size, so a dangling aligned pointer is valid for reads of
                // it, and a value of it was given to `new`: it exists, and nothing dropped it
                // (it needs no drop). It is `Sync` and `'static`: shared from anywhere.
                let f = unsafe { std::ptr::NonNull::<F>::dangling().as_ref() };
                f(engine)
            })
        } else {
            Code::Boxed(Arc::new(f))
        }
    }

    pub(crate) fn call(&self, engine: &mut RmlEngine) -> R {
        match self {
            Code::Plain(f) => f(engine),
            Code::Boxed(f) => f.call(engine),
        }
    }
}

impl<R> Clone for Code<R> {
    fn clone(&self) -> Self {
        match self {
            Code::Plain(f) => Code::Plain(*f),
            Code::Boxed(f) => Code::Boxed(f.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closure_is_a_function_pointer_unless_it_captures() {
        let mut engine = RmlEngine::new();
        let plain = Code::new(|_: &mut RmlEngine| 2);
        assert!(matches!(plain, Code::Plain(_)));
        assert_eq!(plain.clone().call(&mut engine), 2);

        let text = String::from("captured");
        let boxed = Code::new(move |_: &mut RmlEngine| text.len());
        assert!(matches!(boxed, Code::Boxed(_)));
        assert_eq!(boxed.clone().call(&mut engine), 8);
    }

    #[test]
    fn what_is_captured_is_dropped_with_the_code() {
        // A value without size but with a `Drop` isn't left behind either.
        static DROPPED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        struct Guard;
        impl Drop for Guard {
            fn drop(&mut self) {
                DROPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
        let guard = Guard;
        let code = Code::new(move |_: &mut RmlEngine| {
            let _ = &guard;
        });
        assert!(matches!(code, Code::Boxed(_)));
        drop(code);
        assert_eq!(DROPPED.load(std::sync::atomic::Ordering::Relaxed), 1);
    }
}
