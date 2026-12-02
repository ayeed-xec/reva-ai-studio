set -eu

if [ -n "${STUDIO_LAB_PATH:-}" ]; then
    mkdir -p "$HOME/$STUDIO_LAB_PATH"
    cp -R --update=none /srv/lab/. "$HOME/$STUDIO_LAB_PATH/"
fi

exec jupyterhub-singleuser --LabApp.expose_app_in_browser=True "$@"
