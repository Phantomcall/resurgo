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
if ! grep -q config.resurgo ~/.ssh/config 2>/dev/null; then
  new=$(mktemp ~/.ssh/config.XXXXXX)      # takes the place of the old file only once it is complete
  echo 'Include config.resurgo' > $new
  [ ! -f ~/.ssh/config ] || cat ~/.ssh/config >> $new
  mv $new ~/.ssh/config
fi
