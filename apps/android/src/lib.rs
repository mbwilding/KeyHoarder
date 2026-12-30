#![cfg(target_os = "android")]

use jni::{JNIEnv, objects::JObject};

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_keyhoarder_configurator_Devices_bind(
    env: JNIEnv,
    devices: JObject,
) {
    if let (Ok(vm), Ok(devices)) = (env.get_java_vm(), env.new_global_ref(devices)) {
        configurator::device::android::bind(vm, devices);
    }
}

rune::android_main!(configurator::start);
