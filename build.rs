fn main() {
    pkg_config::Config::new()
        .atleast_version("2.2")
        .probe("fluidsynth")
        .expect("libfluidsynth and its headers are required");
}
