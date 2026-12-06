package.path = arg[1]:gsub("main.lua$", "?.lua;") .. package.path

local injected = {}
astral = {
	web = {
		inject = function(options)
			injected[#injected + 1] = options
		end,
	},
}

dofile(arg[1])

assert(#injected == 2)
local wrapper, embed = injected[1], injected[2]
assert(wrapper.hosts[1] == "discord.com" and #wrapper.hosts == 1)
assert(embed.hosts[1] == "youtube-nocookie.com" and #embed.hosts == 1)
assert(wrapper.script:find("/__libdiscord-embed-player.html", 1, true))
assert(wrapper.script:find("150: true", 1, true) and wrapper.script:find("152: true", 1, true))
assert(wrapper.script:find("astral_fix=1", 1, true))
assert(embed.script:find("astral_fix=1", 1, true))
assert(embed.script:find("location.replace", 1, true))
assert(#wrapper.script < 512 * 1024 and #embed.script < 512 * 1024)
