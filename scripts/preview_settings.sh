# Read only documented preview settings. Never export arbitrary project variables.
load_preview_settings() {
  local scope="$1" line
  local env_file="$ROOT_DIR/.env"
  [[ -f "$env_file" ]] || return 0
  while IFS= read -r line || [[ -n "$line" ]]; do
    line="${line%$'\r'}"
    [[ -z "$line" || "$line" =~ ^[[:space:]]*# ]] && continue
    if [[ "$line" =~ ^[[:space:]]*([A-Za-z_][A-Za-z0-9_]*)=(.*)$ ]]; then
      local key="${BASH_REMATCH[1]}"
      case "$key" in
        "PRPL_${scope}_HOST"|"PRPL_${scope}_PORT"|PORT) ;;
        *) continue ;;
      esac
      local val="${BASH_REMATCH[2]}"
      val="${val#\"}"
      val="${val%\"}"
      val="${val#\'}"
      val="${val%\'}"
      if [[ -z "${!key+x}" ]]; then
        printf -v "$key" %s "$val"
      fi
    fi
  done < "$env_file"
}
