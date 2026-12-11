# Homebrew formula for PRPL v1.0.0 (MIT)
class Prpl < Formula
  desc "Compiled zero-GC systems language toolchain"
  homepage "https://prpl-lang.org"
  version "1.0.0"
  license "MIT"
  url "https://github.com/prpl-lang/prpl/releases/download/v1.0.0/prpl-v1.0.0-linux-x86_64.tar.gz"

  def install
    bin.install "prpl"
    man1.install "man/prpl.1"
  end

  test do
    assert_match "prpl", shell_output("#{bin}/prpl --version")
  end
end
