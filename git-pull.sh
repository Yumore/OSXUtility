GIT_SSH_COMMAND='ssh -o ProxyCommand="nc -X connect -x 192.168.137.1:10101 %h %p" -o HostName=ssh.github.com -p 443 -o ConnectTimeout=10' \
timeout 30s git ls-remote origin HEAD
rc=$?
printf 'exit=%s\n' "$rc"

GIT_SSH_COMMAND='ssh -o ProxyCommand="nc -X connect -x 192.168.137.1:10101 %h %p" -o HostName=ssh.github.com -p 443 -o ConnectTimeout=10' \
git pull
