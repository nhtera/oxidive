cask "oxidive" do
  version "0.12.7"
  sha256 "91bd6fe41b3af991306b7a6f4d2fa18b8c21d780d87f17e73374537627da790a"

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
