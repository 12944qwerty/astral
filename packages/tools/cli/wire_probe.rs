use std::collections::BTreeMap;
use std::ffi::CStr;

use astral_core::diagnostics::locate::{
    AstralImageView, astral_locate_function_referencing, astral_locate_host_call,
    astral_locate_unique_caller, astral_read_property_names,
};
use astral_core::wire::properties::{NAMES, astral_wire_resolve_properties, current};

use crate::compat::Probe;

const MAX_NAMES: usize = 2048;
const NAME_STORAGE: usize = 65536;
const OPS_DROPPED: &CStr = c"ops batch dropped";

fn view(image: &[u8]) -> AstralImageView {
    AstralImageView {
        image: image.as_ptr(),
        length: image.len(),
        slide: 0,
        file: 1,
    }
}

fn function_referencing(image: &[u8], needle: &CStr) -> u64 {
    unsafe { astral_locate_function_referencing(&view(image), needle.as_ptr()) }
}

fn host_call(image: &[u8], ops_arrived: u64) -> u64 {
    unsafe { astral_locate_host_call(&view(image), ops_arrived) }
}

fn property_names(image: &[u8]) -> Vec<String> {
    let mut names = vec![core::ptr::null(); MAX_NAMES];
    let mut storage = vec![0 as core::ffi::c_char; NAME_STORAGE];
    let count = unsafe {
        astral_read_property_names(
            &view(image),
            names.as_mut_ptr(),
            MAX_NAMES,
            storage.as_mut_ptr(),
            NAME_STORAGE,
        )
    };
    names[..count]
        .iter()
        .map(|name| {
            unsafe { CStr::from_ptr(*name) }
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn resolve(names: &[String]) -> (usize, Option<String>) {
    let owned: Vec<std::ffi::CString> = names
        .iter()
        .filter_map(|name| std::ffi::CString::new(name.as_str()).ok())
        .collect();
    let pointers: Vec<*const core::ffi::c_char> = owned.iter().map(|name| name.as_ptr()).collect();
    let mut missing = core::ptr::null();
    let resolved =
        unsafe { astral_wire_resolve_properties(pointers.as_ptr(), pointers.len(), &mut missing) };
    let missing = (!missing.is_null()).then(|| {
        unsafe { CStr::from_ptr(missing) }
            .to_string_lossy()
            .into_owned()
    });
    (resolved, missing)
}

pub fn probe(image: &[u8]) -> Probe {
    let ops_arrived = function_referencing(image, OPS_DROPPED);
    let host_call = host_call(image, ops_arrived);
    let names = property_names(image);
    let (resolved, missing) = resolve(&names);
    let table = current();
    let properties: BTreeMap<String, u16> = NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                (*name).to_owned(),
                if missing.is_some() {
                    0
                } else {
                    table.get(index).unwrap_or(0)
                },
            )
        })
        .collect();
    Probe {
        ops_arrived,
        host_call,
        property_count: i64::try_from(names.len()).unwrap_or(i64::MAX),
        resolved: i64::try_from(resolved).unwrap_or(i64::MAX),
        missing,
        properties,
    }
}

fn check(condition: bool, failure: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(format!("locator test: {failure}"))
    }
}

pub fn test_locator(image: &[u8]) -> Result<(), String> {
    let ops_arrived = function_referencing(image, OPS_DROPPED);
    println!("opsArrived at {ops_arrived:#x}");
    check(ops_arrived == 0x0033_3ce8, "opsArrived moved")?;
    check(
        function_referencing(image, c"no such diagnostic anywhere") == 0,
        "found a missing diagnostic",
    )?;
    let host_call = host_call(image, ops_arrived);
    println!("host call at {host_call:#x}");
    check(host_call == 0x7cf00, "host call moved")?;
    check(
        unsafe { astral_locate_unique_caller(&view(image), 0) } == 0,
        "found a caller of offset 0",
    )?;
    let names = property_names(image);
    println!("{} property names", names.len());
    check(names.len() >= 800, "too few property names")?;
    let expected = [
        (0, "absolute"),
        (9, "accessibilityId"),
        (499, "text"),
        (577, "colors"),
        (613, "positions"),
    ];
    for (index, name) in expected {
        check(
            names.get(index).map(String::as_str) == Some(name),
            &format!("property {index} is not {name}"),
        )?;
    }
    let fallback = current();
    let (found, missing) = resolve(&names);
    if let Some(missing) = &missing {
        println!("missing {missing}");
    }
    check(
        missing.is_none() && found == NAMES.len(),
        "not every property resolved",
    )?;
    let unchanged = (0..NAMES.len()).all(|index| fallback.get(index) == current().get(index));
    check(
        unchanged,
        "resolved properties differ from the fallback table",
    )
}
