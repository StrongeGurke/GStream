//! In its own process, because the switch is global and ends everything that is open.

use gstream_api::net;

#[test]
fn turning_encryption_on_ends_what_is_open() {
    let before = net::epoch();
    net::set_encrypted_only(true);
    // Sockets, requests and the player watch this number.
    assert_eq!(net::epoch(), before + 1);
    net::set_encrypted_only(true);
    net::set_encrypted_only(false);
    assert_eq!(net::epoch(), before + 1);
}
