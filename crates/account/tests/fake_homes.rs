mod support;
use support::fake::{temp_home, Fake};

// Catches: the fake's temporary homes outliving their tests again. Each one a test copies the
// debug binary into left about 111 MiB in the temp dir on every run.
#[test]
fn temporary_homes_go_when_their_test_is_done_with_them() {
    let home = temp_home("drop-direct");
    let path = home.to_path_buf();
    std::fs::write(path.join("file"), "x").unwrap();
    drop(home);
    assert!(!path.exists(), "a home from temp_home stayed after it was dropped");

    let fake = Fake::start();
    let homes: Vec<std::path::PathBuf> =
        ["drop-env-a", "drop-env-b"].iter().map(|name| std::path::PathBuf::from(&fake.env(name)["HOME"])).collect();
    assert!(homes.iter().all(|h| h.is_dir()), "a home from env went before its fake");
    drop(fake);
    assert!(homes.iter().all(|h| !h.exists()), "homes from env stayed after the fake was dropped");
}
