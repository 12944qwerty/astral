return [[
(function () {
  if (location.pathname !== '/__libdiscord-embed-player.html') return;
  var BLOCKED = {101: true, 150: true, 152: true, 153: true};
  var HOST = 'https://www.youtube-nocookie.com';
  var native = window.LdShellHost;
  var swapped = false;
  var state;

  function forward(text) {
    if (native) native.postMessage(text);
    else if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ldShell) window.webkit.messageHandlers.ldShell.postMessage(text);
  }

  function report(type, value) {
    forward(JSON.stringify({type: type, value: value}));
  }

  function relayState(next) {
    if (typeof next !== 'number' || next === state) return;
    state = next;
    report('onStateChange', next);
  }

  function relay(frame) {
    function command(func) {
      if (frame.contentWindow) frame.contentWindow.postMessage(JSON.stringify({event: 'command', func: func, args: [], id: 1, channel: 'widget'}), HOST);
    }
    frame.addEventListener('load', function () {
      if (frame.contentWindow) frame.contentWindow.postMessage(JSON.stringify({event: 'listening', id: 1, channel: 'widget'}), HOST);
    });
    addEventListener('message', function (event) {
      if (event.origin !== HOST || event.source !== frame.contentWindow) return;
      var data;
      try { data = JSON.parse(event.data); } catch (error) { return; }
      if (data.event === 'onReady') relayState(5);
      else if (data.event === 'onStateChange') relayState(data.info);
      else if (data.event === 'infoDelivery' && data.info) relayState(data.info.playerState);
      else if (data.event === 'onError') report('onError', data.info);
    });
    window.LdShell = {deliver: function (message) {
      if (message && message.command === 'playVideo') command('playVideo');
    }};
  }

  function swap() {
    var frame = document.querySelector('iframe');
    var match = frame && /\/embed\/([A-Za-z0-9_-]{11})/.exec(frame.src);
    if (swapped || !match) return false;
    swapped = true;
    relay(frame);
    frame.src = HOST + '/embed/' + match[1] + '?enablejsapi=1&playsinline=1&rel=0&autoplay=1&astral_fix=1&origin=' + encodeURIComponent(location.origin);
    return true;
  }

  window.LdShellHost = {postMessage: function (text) {
    var message;
    try { message = JSON.parse(text); } catch (error) {}
    if (message && message.type === 'onError' && BLOCKED[message.value] && swap()) return;
    if (!swapped) forward(text);
  }};
})();
]]
