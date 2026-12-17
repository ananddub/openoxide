#!/usr/bin/env bash
# Live Swarm end-to-end check against a throwaway 3-node docker:dind cluster.
#   OPENOXIDE_E2E_SWARM=1 scripts/e2e-swarm.sh
# Gated: without OPENOXIDE_E2E_SWARM=1 it exits 0 and does nothing. Every sandbox is labelled
# `openoxide-e2e-swarm` and swept on exit; other containers (a panel on :18000) are never touched.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "${OPENOXIDE_E2E_SWARM:-}" != 1 ]; then
    echo "skipped: set OPENOXIDE_E2E_SWARM=1 to run the live Swarm end-to-end test"
    exit 0
fi

label=openoxide-e2e-swarm
net=openoxide-e2e-swarm-net
sweep() {
    ids="$(docker ps -aq --filter "label=$label")"
    # shellcheck disable=SC2086
    [ -z "$ids" ] || docker rm -f -v $ids >/dev/null
    docker network rm "$net" >/dev/null 2>&1 || true
}
trap sweep EXIT

docker network create "$net" >/dev/null
node() {
    docker run -d --privileged --label "$label" --network "$net" --name "$1" docker:dind >/dev/null
    until docker exec "$1" docker info >/dev/null 2>&1; do sleep 1; done
}
for n in swarm-e2e-m1 swarm-e2e-w1 swarm-e2e-w2; do node "$n"; done

docker exec swarm-e2e-m1 docker swarm init --advertise-addr "$(docker inspect -f '{{(index .NetworkSettings.Networks "'"$net"'").IPAddress}}' swarm-e2e-m1)" >/dev/null
token="$(docker exec swarm-e2e-m1 docker swarm join-token -q worker)"
manager="$(docker inspect -f '{{(index .NetworkSettings.Networks "'"$net"'").IPAddress}}' swarm-e2e-m1)"
for n in swarm-e2e-w1 swarm-e2e-w2; do docker exec "$n" docker swarm join --token "$token" "$manager:2377" >/dev/null; done

check() { echo "ok: $1"; }
fail() { echo "FAIL: $1" >&2; exit 1; }

nodes="$(docker exec swarm-e2e-m1 docker node ls -q | wc -l)"
[ "$nodes" = 3 ] || fail "expected 3 nodes, got $nodes"
check "3-node swarm formed"

# The same stack-deploy path the panel uses: a replicated service converges across the workers.
docker exec swarm-e2e-m1 docker network create --driver overlay --attachable openoxide-swarm >/dev/null
docker exec -i swarm-e2e-m1 docker stack deploy --prune -c - openoxide-svc-e2e <<'YML' >/dev/null
version: "3.8"
services:
  app:
    image: nginx:1.27-alpine
    deploy:
      replicas: 3
      update_config: { order: start-first, failure_action: rollback }
    networks: [openoxide-swarm]
networks:
  openoxide-swarm: { external: true }
YML
for _ in $(seq 60); do
    running="$(docker exec swarm-e2e-m1 docker service ps openoxide-svc-e2e_app --filter desired-state=running --format '{{.CurrentState}}' | grep -c '^Running' || true)"
    [ "$running" = 3 ] && break
    sleep 2
done
[ "${running:-0}" = 3 ] || fail "3 replicas did not converge"
check "3 replicas converged"

docker exec swarm-e2e-m1 docker service scale --detach openoxide-svc-e2e_app=2 >/dev/null
sleep 5
docker exec swarm-e2e-m1 docker service update --detach --image nginx:1.26-alpine openoxide-svc-e2e_app >/dev/null
sleep 10
docker exec swarm-e2e-m1 docker service rollback --detach openoxide-svc-e2e_app >/dev/null
check "scale, update and native rollback accepted"

docker exec swarm-e2e-m1 docker stack rm openoxide-svc-e2e >/dev/null
check "stack removed"
echo "swarm e2e passed"
