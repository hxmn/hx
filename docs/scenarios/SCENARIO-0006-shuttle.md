# `hx shuttle`

Three layers, because the command changes the network of the whole machine.

## The command line

`crates/hx/tests/e2e/scenario_0006_shuttle.rs`. A fake `ssh` answers `ssh -G`, and nothing is
locked. Tests that need `ip` or `ifconfig` end early without them.

| Scenario | Expected |
|----------|----------|
| `dry_run_prints_the_whole_change` | The filter, the routes and the DNS settings |
| `a_host_is_needed` | Exit 2 |
| `invalid_values_are_usage_errors` | Exit 2 |
| `a_jump_host_is_a_usage_error` | Exit 2 |
| `port_53_is_a_usage_error` | Exit 2 |
| `an_ssh_session_is_not_cut` | Exit 2 with commands to run instead |
| `the_config_is_used_and_checked` | `host` is taken from the file; `restore` in the file is refused |
| `hidden_subcommands_stay_hidden_and_refuse_people` | Not in the help, not in completions, exit 1 when called |

## The tunnel

`crates/hx-shuttle/tests/e2e/scenario_0006_tunnel.rs`. Programs, hx and the server helper in one
process: packets in memory on one side, sockets on loopback on the other.
Where it matters, over ssh's mux and over QUIC.

| Scenario | Expected |
|----------|----------|
| `data_and_half_closed_connections_get_through` | All bytes both ways, also after one side has finished |
| `many_connections_get_through_at_once` | None waits for another |
| `the_syn_is_held_and_a_refusal_is_passed_on` | The program sees the refusal of the target |
| `a_reset_by_the_server_is_a_reset_for_the_program` | Not a regular end |
| `a_reset_by_the_program_reaches_the_server` | Not a regular end |
| `a_lost_tunnel_resets_connections_and_refuses_new_ones` | No connection hangs |
| `the_tunnel_refuses_to_carry_itself` | A connection to the ssh server is reset |
| `dns_to_any_address_is_answered_by_the_servers_resolver` | An answer to another query is ignored |
| `a_name_is_known_when_the_program_gets_its_address` | The next connection shows the name |
| `the_server_acknowledges_streams_at_once` | More than 256 targets that never answer do not block others |
| `the_fast_path_ends_with_the_connection_that_arranged_it` | QUIC closes with ssh |

## Leaks

`make test-net` runs `tests/net/leaks.py` in Linux VMs. Between two network
namespaces, `probe.py` tries every way out while hx runs, and every packet that
arrives behind the filter is captured. A packet that the guarantee of
[ADR-0009](../adrs/ADR-0009-shuttle-tunnel-and-lock.md) does not name fails the
run.

| Scenario | What happens |
|----------|--------------|
| `steady` | Refused targets and IPv6 fail at once; the filter is deleted by hand and comes back; Ctrl-C restores everything |
| `outage` | ssh is killed, the server disappears, the network changes; the machine stays locked and reconnects |
| `fast` | QUIC is used, blocked, and used again; its port closes when hx dies |
| `crash` | hx and the root helper are killed; the lock stays, the run is resumed, and `--unlock` undoes it |
| `restore` | With `--restore`, a dead connection opens the network and runs `--exec` |
| `lan` | `--lan` opens private networks only, whatever the network claims |
| `terminal` | Ctrl-C and a closed terminal restore the network |
| `screen` | The same with the screen, and a new login from there |
