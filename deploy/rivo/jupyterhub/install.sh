set -eu

mirror_url=${1:?usage: sh install.sh PACKAGE_MIRROR_URL}
source_dir=$(cd "$(dirname "$0")" && pwd)
prefix=/opt/reva-jupyterhub
config_dir=/etc/reva-studio
hub_token=$config_dir/jupyterhub/service_token
studio_token=$config_dir/jupyterhub_token
env_file=$config_dir/jupyterhub.env

for tool in docker nginx node npm python3 openssl envsubst iptables systemctl; do
    if ! command -v "$tool" >/dev/null; then
        echo "install.sh needs $tool on the PATH; install it and run again" >&2
        exit 1
    fi
done

if ! id reva-hub >/dev/null 2>&1; then
    useradd --system --user-group --home-dir /var/lib/reva-jupyterhub --shell /usr/sbin/nologin reva-hub
fi
if getent group reva-studio >/dev/null; then
    usermod --append --groups reva-studio reva-hub
fi

python3 -m venv "$prefix"
"$prefix/bin/pip" install --quiet --requirement "$source_dir/requirements.txt"
npm install --silent --prefix "$prefix/proxy" configurable-http-proxy@5.4.0
install -m 0644 "$source_dir/jupyterhub_config.py" "$prefix/jupyterhub_config.py"
install -d -m 0755 /usr/local/lib/reva-jupyterhub
install -m 0644 "$source_dir/notebook-firewall.sh" /usr/local/lib/reva-jupyterhub/notebook-firewall.sh

if ! docker network inspect reva-notebooks >/dev/null 2>&1; then
    docker network create --driver bridge --internal \
        --opt com.docker.network.bridge.name=reva-nb0 \
        --opt com.docker.network.bridge.enable_icc=false \
        reva-notebooks
fi
docker build --quiet --tag reva-notebook:1 "$source_dir/notebook"

install -d -m 0755 "$config_dir"
install -d -m 0750 -g reva-hub "$config_dir/jupyterhub"
if [ ! -s "$hub_token" ]; then
    (umask 077 && openssl rand -hex 32 > "$hub_token")
fi
chown reva-hub:reva-hub "$hub_token"
chmod 0600 "$hub_token"
if id reva-studio >/dev/null 2>&1; then
    install -m 0600 -o reva-studio -g reva-studio "$hub_token" "$studio_token"
fi
if [ ! -e "$env_file" ]; then
    install -m 0644 "$source_dir/jupyterhub.env" "$env_file"
fi

edge_address=$(docker network inspect reva-notebooks --format '{{(index .IPAM.Config 0).Gateway}}')
EDGE_ADDRESS=$edge_address PACKAGE_MIRROR_URL=$mirror_url \
    envsubst '${EDGE_ADDRESS} ${PACKAGE_MIRROR_URL}' \
    < "$source_dir/nginx/notebook-edge.conf.template" \
    > /etc/nginx/conf.d/reva-notebook-edge.conf
install -m 0644 "$source_dir/nginx/jupyter-upgrade.conf" /etc/nginx/conf.d/reva-jupyter-upgrade.conf
install -d -m 0755 /etc/nginx/snippets
install -m 0644 "$source_dir/nginx/jupyter-location.conf" /etc/nginx/snippets/reva-jupyter.conf

install -d -m 0755 /etc/systemd/system/nginx.service.d
install -m 0644 "$source_dir/systemd/nginx-after-docker.conf" /etc/systemd/system/nginx.service.d/reva-notebooks.conf
install -m 0644 "$source_dir/systemd/reva-notebook-firewall.service" /etc/systemd/system/reva-notebook-firewall.service
install -m 0644 "$source_dir/systemd/reva-jupyterhub.service" /etc/systemd/system/reva-jupyterhub.service

systemctl daemon-reload
systemctl enable reva-notebook-firewall.service reva-jupyterhub.service
systemctl restart reva-notebook-firewall.service
nginx -t
systemctl reload-or-restart nginx
systemctl restart reva-jupyterhub.service
