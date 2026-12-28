# Eklenti şablonu

1. Bu dizini `plugins/<id>/` olarak kopyalayın (ör. `plugins/my-plugin/`).
2. `plugin.toml` içindeki `id`, `entry` ve `permissions` alanlarını düzenleyin.
3. `src/plugin.wat` dosyasını yazın ve derleyin:

   ```powershell
   cargo run -p plugin-wasm --example build_wat -- plugins/my-plugin/src/plugin.wat plugins/my-plugin/my_plugin.wasm
   ```

Kaynak dili olarak Rust, C veya başka bir dili de kullanabilirsiniz; önemli olan çıktının
`shero` host API'sini import eden, `memory` ve (isteğe bağlı) `shero_plugin_init` dışa
aktaran bir core WebAssembly modülü olmasıdır. WASI import eden eklentiler yüklenmez.
