local function fibonacci(value)
	if value < 2 then
		return value
	end
	return fibonacci(value - 1) + fibonacci(value - 2)
end
local started = os.clock()
assert(fibonacci(30) == 832040)
print(string.format("%.2f", (os.clock() - started) * 1000))
