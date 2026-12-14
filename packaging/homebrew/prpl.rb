# Homebrew formula for PRPL v1.0.0-alpha.4 by Radoslav Sandov (MIT)
class Prpl < Formula
  desc "PRPL by Radoslav Sandov — compiled zero-GC systems language toolchain"
  homepage "https://sndv.xyz"
  version "1.0.0-alpha.4"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/thecharge/prpl-lang/releases/download/v1.0.0-alpha.4/prpl-v1.0.0-alpha.4-macos-aarch64.tar.gz"
      sha256 "REPLACE_WITH_MACOS_AARCH64_SHA256"
    end
    on_intel do
      url "https://github.com/thecharge/prpl-lang/releases/download/v1.0.0-alpha.4/prpl-v1.0.0-alpha.4-macos-x86_64.tar.gz"
      sha256 "REPLACE_WITH_MACOS_X86_64_SHA256"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/thecharge/prpl-lang/releases/download/v1.0.0-alpha.4/prpl-v1.0.0-alpha.4-linux-aarch64.tar.gz"
      sha256 "REPLACE_WITH_LINUX_AARCH64_SHA256"
    end
    on_intel do
      url "https://github.com/thecharge/prpl-lang/releases/download/v1.0.0-alpha.4/prpl-v1.0.0-alpha.4-linux-x86_64.tar.gz"
      sha256 "REPLACE_WITH_LINUX_X86_64_SHA256"
    end
  end

  depends_on "zig" => :recommended

  def install
    bin.install "prpl"
    man1.install "man/prpl.1"
  end

  test do
    assert_match "prpl 1.0.0-alpha.4", shell_output("#{bin}/prpl --version")
  end
end
