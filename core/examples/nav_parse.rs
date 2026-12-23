//! What the navigation lane makes of a line of text, for voice tests.
use std::io::BufRead;
fn main() {
    for l in std::io::stdin().lock().lines().map_while(Result::ok) {
        println!("{:?}\t{:?}", oxidive_core::nav::parse(&l), oxidive_core::nav::steer(&l));
    }
}
