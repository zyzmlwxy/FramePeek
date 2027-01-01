# Source this file in Bash after setup-cloud.sh. No shell profile is modified.
export PATH="$HOME/.local/share/framepeek/bin:${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable
if [[ ${1:-} == --android ]]; then
  # Prefer a configured JDK 21, then the system compiler or a parallel JDK 21.
  for compiler in "${JAVA_HOME:-}/bin/javac" "$(command -v javac || true)" \
    /usr/lib/jvm/java-21-*/bin/javac "$HOME/.local/share/framepeek/jdk-21/bin/javac"; do
    if [[ -x "$compiler" ]] && "$compiler" -version 2>/dev/null | grep -Eq '^javac 21([.]|$)'; then
      JAVA_HOME=$(dirname "$(dirname "$(readlink -f "$compiler")")")
      export JAVA_HOME
      export PATH="$JAVA_HOME/bin:$PATH"
      break
    fi
  done
  unset compiler
  export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
  export NDK_HOME="$ANDROID_HOME/ndk/29.0.14206865"
  export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$PATH"
fi
