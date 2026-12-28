# Describes the cluster to virtax-install: which server does what, and where the shared storage is.
step "cluster file"
cat > cluster.toml <<Y
[release]
version = "$VER"
[cluster]
dead_after = 15
addresses = "10.128.0.0/12"
name_servers = ["1.1.1.1", "8.8.8.8"]
[[cluster.ranges]]
name = "ports"
use = "ports"
blocks = ["10.77.0.100/32"]
[cluster.worker]
outside = "eth0"
[cluster.worker.storage.target]
paths = ["10.77.0.10:4420"]
subsystem = "nqn.2026-12.resurgo:pool"
[cluster.worker.storage.pools.storage-1]
nguid = "ce523a37-6d45-4c82-8c87-26be7a23ffe0"
[[control]]
name = "ctl-0"
ssh = "ubuntu@10.77.0.10"
at = "10.77.0.10"
[[ingress]]
name = "ingress-0"
ssh = "ubuntu@10.77.0.10"
at = "10.77.0.11"
addresses = ["10.77.0.100"]
edge = ["eth0"]
[[worker]]
name = "worker-0"
ssh = "ubuntu@10.77.0.20"
at = "10.77.0.20"
[worker.storage.target]
host_nqn = "nqn.2014-08.resurgo:worker-0"
host_id = "9927973b-576a-4b2a-a9dc-46476fbd21e1"
[[worker]]
name = "worker-1"
ssh = "ubuntu@10.77.0.21"
at = "10.77.0.21"
[worker.storage.target]
host_nqn = "nqn.2014-08.resurgo:worker-1"
host_id = "4b1f0c2e-8d7a-4e95-b3c6-1a2d9e8f7c60"
Y
