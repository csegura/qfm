# Source this file from ~/.zshrc or ~/.bashrc:  . /usr/share/qfm/qfm.sh
# fm opens qfm; Ctrl+X there changes the folder of the shell.
fm() {
    local cwd_file code
    cwd_file="$(mktemp)" || return
    qfm --cwd-file "$cwd_file" "$@" < /dev/tty
    code=$?
    [[ -s "$cwd_file" ]] && cd -- "$(<"$cwd_file")"
    command rm -f -- "$cwd_file"
    return $code
}
