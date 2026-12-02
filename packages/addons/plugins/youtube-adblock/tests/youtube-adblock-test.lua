local injected
package.path = (arg[1]:match("(.*/)") or "./") .. "?.lua;" .. package.path
astral = {
	web = {
		inject = function(options)
			injected = options
		end,
	},
}
dofile(arg[1])
assert(injected.hosts[1] == "youtube.com" and injected.hosts[2] == "youtube-nocookie.com")
assert(injected.script:find("__astralYoutubeAdblock", 1, true))
assert(injected.script:find("adPlacements", 1, true))
assert(not injected.script:find("unbound", 1, true))
print("youtube-adblock ok")
