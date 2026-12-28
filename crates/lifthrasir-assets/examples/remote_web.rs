//! Generate a signed test release on desktop. Resolve it through Bevy in a browser.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lifthrasir_distribution::*;
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("expected new output directory")?,
    );
    fs::create_dir(&root)?;
    let write = |name: String, bytes: Vec<u8>| -> std::io::Result<()> {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, bytes)
    };
    let key = SigningKey::from_bytes(&[23; 32]);
    let trust = Trust {
        channel: "fixture".into(),
        key: key.verifying_key(),
    };
    assert_eq!(trust.key.as_bytes(), &FIXTURE_KEY);
    let (entry, bytes) = encode_object(b"signed web fixture", Codec::Zstd)?;
    write(entry.object_path(), bytes)?;
    let path = "ui/test.bin".to_string();
    let mut ranges = vec![];
    for i in partition(vec![(path.clone(), entry)])? {
        write(i.range.index_path(), i.bytes)?;
        ranges.push(i.range);
    }
    let manifest = Manifest {
        schema: 1,
        channel: trust.channel.clone(),
        reader: 1,
        content_version: 1,
        bootstrap: vec![path],
        ranges,
    };
    let issued = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let signed = sign_release(
        &Publication {
            manifest,
            sequence: 1,
            issued,
            expires: issued + 3600,
        },
        &key,
    )?;
    write(
        verify_pointer(&signed.pointer, &trust, issued)?.manifest_path(),
        signed.manifest,
    )?;
    write("latest.json".into(), signed.pointer)?;
    Ok(())
}

/// Public half of the disposable fixture key. Never load a key from the content origin.
const FIXTURE_KEY: [u8; 32] = [
    49, 222, 190, 85, 211, 124, 114, 39, 104, 177, 55, 19, 28, 170, 96, 135, 8, 11, 46, 11, 96,
    185, 75, 215, 133, 209, 69, 117, 207, 164, 152, 188,
];

#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn browser_remote_round_trip(evict: bool) -> Result<Vec<u8>, String> {
    load(evict).await.map_err(|e| e.to_string())
}

/// Start the minimal host, activate the authenticated session, and return reader bytes.
#[cfg(target_arch = "wasm32")]
async fn load(evict: bool) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use bevy::{
        app::{App, TaskPoolPlugin},
        asset::{AssetPath, AssetPlugin, AssetServer},
    };
    use futures_lite::AsyncReadExt;
    use lifthrasir_assets::source::register_distribution_source;
    use lifthrasir_distribution::*;
    let mut app = App::new();
    app.add_plugins(TaskPoolPlugin::default());
    let gate = register_distribution_source(&mut app);
    app.add_plugins(AssetPlugin::default());
    let trust = Trust {
        channel: "fixture".into(),
        key: VerifyingKey::from_bytes(&FIXTURE_KEY)?,
    };
    let backend = web_backend(WebOptions {
        scope: trust.scope(),
        root: "https://127.0.0.1:18444/".into(),
        budget: 1 << 20,
        memory: 4096,
    })
    .await?;
    let release = pin(&backend, &trust, (js_sys::Date::now() / 1000.) as u64).await?;
    gate.ready(prepare_remote(backend.clone(), release).await?)?;
    let path = AssetPath::parse("ro://ui/test.bin");
    let source = app
        .world()
        .resource::<AssetServer>()
        .get_source(path.source())?;
    let mut bytes = Vec::new();
    source
        .reader()
        .read(path.path())
        .await?
        .read_to_end(&mut bytes)
        .await?;
    if evict {
        backend.apply(StoreOp::Evict(identify(&bytes))).await?;
    }
    Ok(bytes)
}
