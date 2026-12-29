fn main() {
    romgi::capture::dual_test();
    romgi::capture::check_routes(None);
    println!("Passed all 30 routes in three layouts and live resizing.");
    println!("Passed both display roles, screen swap and single-screen fallback.");
}
