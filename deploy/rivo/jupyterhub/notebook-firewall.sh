set -eu

bridge=reva-nb0
edge_port=8100
chain=REVA-NOTEBOOKS

iptables -N "$chain" 2>/dev/null || iptables -F "$chain"
iptables -A "$chain" -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
iptables -A "$chain" -p tcp --dport "$edge_port" -j ACCEPT
iptables -A "$chain" -j REJECT --reject-with icmp-port-unreachable

iptables -C INPUT -i "$bridge" -j "$chain" 2>/dev/null || iptables -I INPUT -i "$bridge" -j "$chain"
iptables -C DOCKER-USER -i "$bridge" -j REJECT 2>/dev/null || iptables -I DOCKER-USER -i "$bridge" -j REJECT
