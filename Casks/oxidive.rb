cask "oxidive" do
  version "0.12.4"
  sha256 "e08f016b272198c2e73022d70632aaaa5f1414de28f6c868538f124df8d78809"

  url "https://github.com/nhtera/oxidive/releases/download/v#{version}/Oxidive-#{version}.dmg"
  name "Oxidive"
  desc "Tell your Mac what to do, by voice or by typing, and watch it happen"
  homepage "https://github.com/nhtera/oxidive"

  depends_on macos: ">= :sonoma"
  depends_on arch: :arm64

  app "Oxidive.app"

  zap trash: [
    "~/Library/Application Support/Oxidive",
    "~/Library/Logs/Oxidive",
    "~/Library/Preferences/dev.nhtera.oxidive.plist",
  ]
end
