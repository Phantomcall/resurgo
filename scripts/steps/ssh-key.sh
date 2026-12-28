# Makes the key that opens the three servers. It exists only on this host.
[ -f id ] || ssh-keygen -q -t ed25519 -N '' -f id
