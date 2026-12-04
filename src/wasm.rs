use std::cell::RefCell;

use crate::{Error, Result, Runtime, MAX_APK_BYTES};

#[derive(Default)]
struct Bridge {
    input: Vec<u8>,
    runtime: Option<Runtime>,
    output: Vec<u8>,
}

impl Bridge {
    fn publish(&mut self, result: Result<()>) -> u32 {
        let (status, output) = match result {
            Ok(()) => match self.runtime.as_ref() {
                Some(runtime) => (0, runtime.snapshot()),
                None => (1, Error::state("load an APK first").as_json()),
            },
            Err(error) => (1, error.as_json()),
        };
        self.output = output.to_string().into_bytes();
        status
    }
}

thread_local! {
    static BRIDGE: RefCell<Bridge> = RefCell::new(Bridge::default());
}

// The JS host writes exactly len bytes into this allocation before calling rt_load.
// Copy output bytes before the next operation that may replace its allocation.
#[no_mangle]
pub extern "C" fn rt_input_reserve(len: usize) -> *mut u8 {
    BRIDGE.with_borrow_mut(|bridge| {
        bridge.input.clear();
        if len == 0 || len > MAX_APK_BYTES || bridge.input.try_reserve_exact(len).is_err() {
            bridge.runtime = None;
            bridge.publish(Err(Error::malformed(
                "APK input must be between 1 byte and 16 MiB",
            )));
            return std::ptr::null_mut();
        }
        bridge.input.resize(len, 0);
        bridge.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn rt_load() -> u32 {
    BRIDGE.with_borrow_mut(|bridge| {
        let input = std::mem::take(&mut bridge.input);
        match Runtime::load(&input) {
            Ok(runtime) => {
                bridge.runtime = Some(runtime);
                bridge.publish(Ok(()))
            }
            Err(error) => {
                bridge.runtime = None;
                bridge.publish(Err(error))
            }
        }
    })
}

fn operate(operation: impl FnOnce(&mut Runtime) -> Result<()>) -> u32 {
    BRIDGE.with_borrow_mut(|bridge| {
        let result = bridge
            .runtime
            .as_mut()
            .ok_or_else(|| Error::state("load an APK first"))
            .and_then(operation);
        bridge.publish(result)
    })
}

#[no_mangle]
pub extern "C" fn rt_probe() -> u32 {
    operate(|runtime| runtime.probe().map(|_| ()))
}

#[no_mangle]
pub extern "C" fn rt_launch() -> u32 {
    operate(Runtime::launch)
}

#[no_mangle]
pub extern "C" fn rt_tap() -> u32 {
    operate(Runtime::tap)
}

#[no_mangle]
pub extern "C" fn rt_advance(elapsed_ms: u32) -> u32 {
    operate(|runtime| runtime.advance(elapsed_ms))
}

#[no_mangle]
pub extern "C" fn rt_save() -> u32 {
    operate(Runtime::save)
}

#[no_mangle]
pub extern "C" fn rt_restore() -> u32 {
    operate(Runtime::restore)
}

#[no_mangle]
pub extern "C" fn rt_output_ptr() -> *const u8 {
    BRIDGE.with_borrow(|bridge| bridge.output.as_ptr())
}

#[no_mangle]
pub extern "C" fn rt_output_len() -> usize {
    BRIDGE.with_borrow(|bridge| bridge.output.len())
}
