// The stock engine binary: the engine with no game-specific Rust extensions. A game that needs
// its own minigames, overworld or screens builds its own binary the same way (see src/lib.rs).
fn main() -> vns::ggez::GameResult {
    vns::Engine::new().run()
}
