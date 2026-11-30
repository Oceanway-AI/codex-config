// Developer-only binary. The installed executable never consults fixture endpoints.
fn main() {
    if let Err(e) = cc_switch_lib::oceanway_media::local_host_fixture() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
