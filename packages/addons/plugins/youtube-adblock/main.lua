local adblock = require("lib.adblock")

local YOUTUBE_HOSTS = { "youtube.com", "youtube-nocookie.com" }

astral.web.inject({ hosts = YOUTUBE_HOSTS, script = adblock })
