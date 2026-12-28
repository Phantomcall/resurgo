# Lets ssh, and so virtax-install, reach the servers without questions.
mkdir -p -m 700 ~/.ssh
cat > ~/.ssh/config.resurgo <<Y
Host 10.77.0.*
  User ubuntu
  IdentityFile $W/id
  StrictHostKeyChecking no
  UserKnownHostsFile /dev/null
  LogLevel ERROR
Y
grep -q config.resurgo ~/.ssh/config 2>/dev/null || { printf 'Include config.resurgo\n' | cat - ~/.ssh/config 2>/dev/null > /tmp/c || true; mv /tmp/c ~/.ssh/config; chmod 600 ~/.ssh/config; }
