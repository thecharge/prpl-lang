#!/usr/bin/env bash
# Resolve both lightweight and annotated release tags before any publication.
remote_tag_commit() {
  local refs commit
  refs="$(git ls-remote --tags origin "refs/tags/${TAG}" "refs/tags/${TAG}^{}")" || return 1
  commit="$(awk -v ref="refs/tags/${TAG}^{}" '$2 == ref { print $1 }' <<<"$refs")"
  if [[ -z "$commit" ]]; then
    commit="$(awk -v ref="refs/tags/${TAG}" '$2 == ref { print $1 }' <<<"$refs")"
  fi
  printf '%s\n' "$commit"
}

check_tag_identity() {
  if [[ "$PAGES_ONLY" -eq 0 ]]; then
    LOCAL_TAG_SHA="$(git rev-parse -q --verify "refs/tags/${TAG}^{commit}" || true)"
    REMOTE_TAG_SHA="$(remote_tag_commit)" || fail "Could not verify the remote release tag"
    for existing in "$LOCAL_TAG_SHA" "$REMOTE_TAG_SHA"; do
      if [[ -n "$existing" && "$existing" != "$HEAD_SHA" ]]; then
        fail "Existing tag ${TAG} points to ${existing}, expected ${HEAD_SHA}"
      fi
    done
  fi
}

push_verified_tag() {
  [[ "$(git rev-parse HEAD)" == "$HEAD_SHA" && -z "$(git status --porcelain)" ]] || fail "Candidate changed before tagging"
  if [[ -z "$REMOTE_TAG_SHA" ]]; then
    if [[ -z "$LOCAL_TAG_SHA" ]]; then
      git tag -a "$TAG" -m "PRPL ${TAG} (${HEAD_SHA:0:8})"
    fi
    ./scripts/check_push_policy.sh origin
    git push origin "refs/tags/${TAG}"
  fi
  [[ "$(remote_tag_commit)" == "$HEAD_SHA" ]] || fail "Remote tag SHA mismatch"
}

