fn main() {
    // Vendored data refreshes live in scripts/refresh-vendored-data.sh
    // (run by `make refresh-vendored-data` and the release workflow).
    println!("cargo:rerun-if-changed=assets/oui.csv");
    // Release notes and terms updates are embedded at compile time (`rust-embed`
    // with `debug-embed`). Cargo tracks only files the build already read, so a
    // file added to the folder would otherwise ship in no build until something
    // else changed. A directory here is rescanned for any change inside it.
    println!("cargo:rerun-if-changed=release-notes");
    // Migrations are embedded the same way (`migration_runner::EmbeddedMigrations`).
    println!("cargo:rerun-if-changed=migrations");

    // Windows: delay-load the Npcap runtime (packet.dll). pnet links Packet.lib, which makes
    // packet.dll a load-time import, so without Npcap installed an exe fails to even start
    // (0xC0000135). Delay-loading defers the load to the first Packet* call. A failed delay-load
    // raises 0xC06D007E and kills the process, so every Packet* call must sit behind
    // `pnet_datalink::winpcap::packet_dll_available()`. The vendored pnet_datalink does that in
    // `channel()`, and its `interfaces()` makes no Packet* call at all.
    // (wpcap.dll is not imported, so it needs no delay-load entry.) Applied to every linked target,
    // not just the daemon, so Windows test binaries also start on a host without Npcap.
    #[allow(clippy::disallowed_methods, reason = "Set by Cargo")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-arg=/DELAYLOAD:packet.dll");
        println!("cargo:rustc-link-arg=delayimp.lib");
        // The server's root future runs on the main thread (`block_on`), or under the Service
        // Control Manager on the thread it starts for the service. Both get the exe's default
        // stack, 1 MB on Windows against Linux's 8 MB, and a debug server overflowed it right after
        // startup. 8 MB, matching the server's worker threads.
        println!("cargo:rustc-link-arg-bin=server=/STACK:8388608");
    }
}
