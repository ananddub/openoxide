# Battle test report (2026-12-09)

Tested on http://127.0.0.1:18000 with headless Chrome and real local containers (private `registry:2`, MinIO, OpenBao, Postgres, nginx, a throwaway SMTP sink).

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --check` | clean |
| `cargo test --workspace` | 588 passed, 0 failed, 7 ignored |
| `cargo clippy --all-targets` | passes; 2 deprecation warnings in `crates/platform` test files I did not edit |
| `npm run types:check` | clean |
| `vp check` on the 9 modified TS/TSX files | clean |
| `npm run build` | succeeds (SSR build not run) |

## Bugs fixed

**Deployments and registry**
- Cancelling a deployment left the remote build running. The SSH command is now terminated when cancelled.
- Image-source apps could not deploy from a private registry. Added an image deploy plan with `docker login`, image qualification and password redaction.
- Registry test reported success on a 401. It now fails, and handles Bearer token challenges.

**Backups and storage**
- S3 test passed for a missing bucket. It now lists the bucket.
- Backup sheet offered a "Local / Default" destination; a destination is now required.

**Deletes that broke dependants (now blocked with a message)**
- Server with services, SSH key used by servers, environment with services, S3 destination used by backups, registry used by services.

**Forms**
- Registry, Schedules, Mail and Notifications sheets now keep their input and show errors when a save is rejected. Vault and Destinations show errors too.
- Schedules now require a target service.
- The Host server's SSH key, user and port could not be edited.

**Other**
- SMTP notification channels silently sent nothing. They now send (added the `lettre` dependency).
- Editing a notification channel did not prefill its settings. Secrets are still never sent to the browser.
- Infra logs panicked the request.
- `/api/v1` returned 500 instead of 401 without credentials.
- Audit Log missed changes to registries, destinations, vault providers, tags, mail and DNS providers, notification channels and schedule edits.

## Verified working

- **Registry:** add, test, edit; private image pull and deploy; redeploy; a failed redeploy restored the previous container.
- **Deployments:** cancel, rejected double deploy and double cancel, live logs; service restart, stop, logs, terminal.
- **S3:** Postgres backup and restore (data reverted), volume backup and restore, `keep_latest` retention. Volume restore extracts over the volume, so files added later remain.
- **Schedules:** create, cron type-ahead and errors, run, output, failure exit, pause, timed firing, in-container service cron, delete.
- **Vault and environments:** correct values in Database and Swarm Stack containers, no secrets seen in logs.
- **Other modules:** SMTP alert on a real deploy; Mail, Tags and Certificates CRUD; DNS validation and failure messages; profile, password, sessions, audit CSV; Infra status, files, logs, path traversal block; cross-user server access returns 403; server and database terminals; Architecture tab renders.

## Not available in the product (not built)

- No API token issuance, so external clients cannot use `/api/v1`. This needs a product decision.
- No two-factor authentication.
- No manual rollback, only redeploy and automatic restore on failure.
- No in-app notification inbox or mark-read.
- Schedules keep only the last run, and a running one cannot be cancelled.
- Certificates are stored but never installed on servers, so `auto_renew` does nothing.

## Limits and untested

- Slack, Resend, Telnyx and DNS providers were not tested with real credentials.
- The SMTP "test" button checks the connection only, not the credentials.
- Registry and S3 tests run from the panel, not from the target server.
- Infra apply, start, stop, restart and file write were not exercised because Traefik is live and shared.
- Remote server bootstrap with a password and the gRPC host transport were not tested.
- Image-source apps publish the service port to the same container port (port 18555 maps to 18555, even for nginx on 80). Left as is.

## Something to look at

Traefik logs `Router uses a nonexistent certificate resolver letsencrypt` for `openoxide-svc-4`. I did not touch it.

## Cleanup

Test user, projects, services, servers, keys, providers, containers, images, volumes, networks and the SMTP sink were removed. I also removed `/root/.docker/config.json` on the host, which my registry login had created. Containers, images, volumes and networks match the snapshots taken before testing. `openoxide-svc-2`, `openoxide-svc-3` and `openoxide-traefik` are still running. The pre-existing `tmp-source@example.test` user was left alone.
