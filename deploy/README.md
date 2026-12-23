# Running the standalone decision CLI

Build from a clean checkout. Install Rust stable, both MUSL targets and Docker Buildx with Linux ARM64 and AMD64 runtime support (native or emulated). Pin the compiler and builder versions in your deployment pipeline and record the image digest. The script uses the root lockfile and does not publish images.

```sh
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
bash tools/images.sh
docker run --rm -i --network none --read-only ai-native-protocol:0.2.0-amd64 pack kafka-value@1 < examples/split.json
```

The images contain only a non-root CLI. The build checks that describe produces identical output across architectures. A healthy run exits zero and emits one complete JSON record. There is no listening socket, persistent key, daemon readiness probe or automatic retry. Discard partial output after termination. Use finite input and enforce a deadline in the calling process.

## Kubernetes

Load the matching image into each target node's runtime. This job uses Never to prevent unintended pulls. For a private registry substitute your immutable image digest and set the pull policy appropriately.

```sh
kubeconform -strict -summary deploy/job.yaml
kubectl create -f deploy/job.yaml
# For an ARM64 cluster, change both the image tag and node selector
sed 's/amd64/arm64/g' deploy/job.yaml | kubectl create -f -
```

Inspect the generated Job with kubectl logs and wait for Complete. Each example exits after printing the supported profile. No peer identity crosses job boundaries.

## Upgrade boundaries

Run all four conformance configurations before changing images. Compare describe output and replay negotiation fixtures before moving callers. Roll back by digest. Version 0.2.0 alone cannot identify a build. The separate P2P library pins an alpha stream adapter. Keep it out of the CLI image. Recheck cancellation, stream rejection, identity restoration, overload and independent peer interoperability on every adapter upgrade. A long-running host must mount its own protected identity, stop admitting work before shutdown and reconcile pending receipts before announcing readiness.
