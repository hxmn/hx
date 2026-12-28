# BACKLOG-0003: Run `make test-net` after its port to Python

`scripts/test_net.py` replaced `tests/net/run.sh` (ADR-0012) on a machine
without Lima. It has only been run against a stand-in for `limactl`. Run it
once against the real VMs. The files it copies into them did not change.
