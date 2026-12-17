function __xt_start --on-event fish_preexec
    printf '\033]133;C;%s;cmdline_url=%s\a' (date +%s.%N) (string escape --style=url -- "$argv[1]")
end
function __xt_finish --on-event fish_postexec
    set -l rc $status
    printf '\033]133;D;%s;%s\a' $rc (date +%s.%N)
end
