# Homebrew formula for PRPL v1.0.0 (MIT)
class Prpl < Formula
  desc "Compiled zero-GC systems language toolchain"
  homepage "https://github.com/thecharge/prpl-lang"
  version "1.0.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/thecharge/prpl-lang/releases/download/v1.0.0/prpl-v1.0.0-macos-aarch64.tar.gz"
      sha256 "REPLACE_WITH_MACOS_AARCH64_SHA256"
    end
    on_intel do
      url "https://github.com/thecharge/prpl-lang/releases/download/v1.0.0/prpl-v1.0.0-macos-x86_64.tar.gz"
      sha256 "REPLACE_WITH_MACOS_X86_64_SHA256"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/thecharge/prpl-lang/releases/download/v1.0.0/prpl-v1.0.0-linux-aarch64.tar.gz"
      sha256 "REPLACE_WITH_LINUX_AARCH64_SHA256"
    end
    on_intel do
      url "https://github.com/thecharge/prpl-lang/releases/download/v1.0.0/prpl-v1.0.0-linux-x86_64.tar.gz"
      sha256 "REPLACE_WITH_LINUX_X86_64_SHA256"
    end
  end

  depends_on "zig" => :recommended

  def install
    bin.install "prpl"
    man1.install "man/prpl.1"
  end

  test do
    assert_match "prpl 1.0.0", shell_output("#{bin}/prpl --version")
  end
end
