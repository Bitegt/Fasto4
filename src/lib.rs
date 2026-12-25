mod fx;
mod pad;
pub mod runner;
mod screen;
pub mod ui;

#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let data = app.internal_data_path().expect("no data dir");
    let assets = app.clone();
    let source: runner::Source = std::sync::Arc::new(move || {
        let asset = assets.asset_manager().open(c"runtime.bin")
            .ok_or_else(|| std::io::Error::other("в APK нет архива среды"))?;
        let len = asset.length() as u64;
        Ok((Box::new(asset) as Box<dyn std::io::Read>, len))
    });
    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |b| { b.with_android_app(app); })),
        ..Default::default()
    };
    let _ = eframe::run_native("Fasto4", options, Box::new(move |cc| {
        cc.egui_ctx.set_zoom_factor(1.1);
        Ok(Box::new(ui::Fasto4::new(&cc.egui_ctx, data, "/sdcard/Download".into(), source.clone())))
    }));
}
