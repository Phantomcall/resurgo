# Shares ctl-0's big disk with both workers. pool-target, beside this file, runs on ctl-0 at every start.
step "shared storage"
$S ubuntu@10.77.0.10 'set -e; sudo tee /usr/local/sbin/pool-target >/dev/null; sudo chmod +x /usr/local/sbin/pool-target
printf "[Unit]\nAfter=network-online.target\nWants=network-online.target\n[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart=/usr/local/sbin/pool-target\n[Install]\nWantedBy=multi-user.target\n" | sudo tee /etc/systemd/system/pool-target.service >/dev/null
sudo systemctl daemon-reload; sudo systemctl enable --now pool-target; sudo dmesg | grep -i nvmet | tail -3' < "$SCRIPTS/steps/pool-target"
