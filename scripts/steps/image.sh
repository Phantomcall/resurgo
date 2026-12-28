# Downloads the Ubuntu image that all three servers start from, and checks that it is genuine.
step "ubuntu image"
U=https://cloud-images.ubuntu.com/releases/26.04/release
I=ubuntu-26.04-server-cloudimg-amd64.img
[ -f $I ] || { curl -fsSL $U/SHA256SUMS -o SUMS; curl -fsSL $U/$I -o $I.part; mv $I.part $I; }
grep "[ *]$I\$" SUMS | sha256sum -c -
