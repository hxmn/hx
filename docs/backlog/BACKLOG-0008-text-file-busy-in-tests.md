# BACKLOG-0008: "Text file busy" in the download tests of `hx shuttle`

Found while `hx copy` was added. `fetch::tests::downloads_a_checked_release` in
`crates/hx-shuttle/src/fetch.rs` failed once in about 25 runs with
`ExecutableFileBusy`. The tests write shell scripts and run them. If another
test starts a process while a script is open for writing, the child holds the
file open for a moment, and Linux refuses to run it. Starting the scripts with
`sh <script>`, or trying again on that error in the tests, would avoid it.
