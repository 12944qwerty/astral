use std::path::Path;
use std::sync::OnceLock;

use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle};
use objc2_metric_kit::{MXDiagnosticPayload, MXMetricManager, MXMetricManagerSubscriber};
use serde_json::json;

use crate::runtime::shared::Shared;

static SUBSCRIBER: OnceLock<Shared<CrashSubscriber>> = OnceLock::new();

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn app_images() -> String {
    let bundle = NSBundle::mainBundle();
    let loaded: Vec<String> = crate::launch::facts::loaded_images()
        .iter()
        .map(|image| file_name(image))
        .collect();
    json!({
        "loaded": loaded,
        "executable": bundle.executablePath().map(|path| file_name(&path.to_string())).unwrap_or_default(),
        "frameworks": bundle.privateFrameworksPath().map(|path| path.to_string()).unwrap_or_default(),
    })
    .to_string()
}

fn record(payloads: &NSArray<MXDiagnosticPayload>) {
    let images = app_images();
    for payload in payloads {
        let report = unsafe { payload.JSONRepresentation() };
        astral_core::app::record_diagnostics(&String::from_utf8_lossy(&report.to_vec()), &images);
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "AstralCrashSubscriber"]
    struct CrashSubscriber;

    unsafe impl NSObjectProtocol for CrashSubscriber {}

    unsafe impl MXMetricManagerSubscriber for CrashSubscriber {
        #[unsafe(method(didReceiveDiagnosticPayloads:))]
        fn did_receive_diagnostic_payloads(&self, payloads: &NSArray<MXDiagnosticPayload>) {
            record(payloads);
        }
    }
);

fn subscribe() {
    let subscriber: Retained<CrashSubscriber> =
        unsafe { msg_send![CrashSubscriber::alloc(), init] };
    let manager = unsafe { MXMetricManager::sharedManager() };
    unsafe { manager.addSubscriber(ProtocolObject::from_ref(&*subscriber)) };
    let past = unsafe { manager.pastDiagnosticPayloads() };
    record(&past);
    let _ = SUBSCRIBER.set(Shared(subscriber));
}

#[unsafe(no_mangle)]
pub extern "C" fn AstralStartCrashReports() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let utility = GlobalQueueIdentifier::QualityOfService(DispatchQoS::Utility);
    DispatchQueue::global_queue(utility).exec_async(subscribe);
}
