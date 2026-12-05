use astral_core::app::{self, exchange, network};

use crate::text::{AstralOwned, AstralText};

#[repr(C)]
pub struct AstralRequestProbe {
    pub method: AstralText,
    pub url: AstralText,
    pub host: AstralText,
    pub path: AstralText,
    pub headers: AstralText,
    pub json_body: bool,
}

#[repr(C)]
#[derive(Default)]
pub struct AstralRequestPlan {
    pub block: bool,
    pub mark_staff: bool,
    pub transform_message: bool,
    pub intercept: bool,
    pub rewrite_image: bool,
    pub handles: bool,
}

fn with_probe<T>(probe: &AstralRequestProbe, work: impl FnOnce(&network::Probe) -> T) -> T {
    let (method, url, host, path, headers) = (
        probe.method.text(),
        probe.url.text(),
        probe.host.text(),
        probe.path.text(),
        probe.headers.text(),
    );
    work(&network::Probe {
        method: &method,
        url: &url,
        host: &host,
        path: &path,
        headers: &headers,
        json_body: probe.json_body,
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_ios_note_request(probe: *const AstralRequestProbe) {
    if let Some(probe) = unsafe { probe.as_ref() } {
        with_probe(probe, network::note);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn astral_ios_plan_request(
    probe: *const AstralRequestProbe,
) -> AstralRequestPlan {
    let Some(probe) = (unsafe { probe.as_ref() }) else {
        return AstralRequestPlan::default();
    };
    let plan = with_probe(probe, network::plan);
    AstralRequestPlan {
        block: plan.block,
        mark_staff: plan.mark_staff,
        transform_message: plan.transform_message,
        intercept: plan.intercept,
        rewrite_image: plan.rewrite_image,
        handles: plan.handles(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_network_begin(request: AstralText) -> AstralOwned {
    AstralOwned::text(exchange::begin(&request.text(), exchange::EVERY_STAGE).to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_network_finish(exchange_id: u64, response: AstralText) -> AstralOwned {
    AstralOwned::optional(
        exchange::finish(exchange_id, &response.text()).map(|value| value.to_string()),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_network_abandon(exchange_id: u64) {
    exchange::abandon(exchange_id);
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_mark_staff_ready(message: AstralText) -> AstralOwned {
    AstralOwned::optional(network::mark_staff_ready(&message.text()))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_note_compressed_frame() {
    network::note_compressed_frame();
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_note_blocked_request() {
    app::note_blocked_request();
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_process_gateway(message: AstralText) -> AstralOwned {
    AstralOwned::optional(app::process_gateway_message(&message.text()))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_process_outgoing_gateway(message: AstralText) -> AstralOwned {
    AstralOwned::optional(app::process_outgoing_gateway(&message.text()))
}

#[unsafe(no_mangle)]
pub extern "C" fn astral_ios_wants_uncompressed_gateway() -> bool {
    network::wants_uncompressed_gateway()
}
