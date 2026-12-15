package air.net {
    import flash.events.Event;
    import flash.events.EventDispatcher;
    import flash.events.IOErrorEvent;
    import flash.events.SecurityErrorEvent;
    import flash.events.TimerEvent;
    import flash.events.WebSocketEvent;
    import flash.net.Socket;
    import flash.utils.Timer;

    [API("729")]
    [Ruffle(InstanceAllocator)]
    public class WebSocket extends EventDispatcher {
        public static const fmtTEXT:uint = 1;
        public static const fmtBINARY:uint = 2;
        public static const fmtCLOSE:uint = 8;
        public static const fmtPING:uint = 9;
        public static const fmtPONG:uint = 10;

        private var _timer:Timer;
        private var _protocol:String = null;
        private var _closeReason:int = 0;

        public function get protocol():String { return _protocol; }
        public function set protocol(value:String):void { _protocol = value; }
        public function get closeReason():int { return _closeReason; }

        public function connect(url:String, protocols:Vector.<String> = null):void {
            connectNative(url, protocols);
            _protocol = null;
            _closeReason = 0;
            _timer = new Timer(10);
            _timer.addEventListener(TimerEvent.TIMER, readEvents);
            _timer.start();
        }

        public function close(reasonCode:uint = 1000):void {
            closeNative(reasonCode);
            stopPolling();
            _closeReason = reasonCode;
        }

        public function startServer(socket:Socket):void {
            throw new Error("AIR WebSocket server mode is unavailable in this runtime.");
        }

        public native function sendMessage(opcode:uint, data:*):void;
        private native function connectNative(url:String, protocols:Vector.<String>):void;
        private native function closeNative(reasonCode:uint):void;
        private native function pollNative():Array;

        private function stopPolling():void {
            if (_timer != null) {
                _timer.stop();
                _timer.removeEventListener(TimerEvent.TIMER, readEvents);
                _timer = null;
            }
        }

        private function readEvents(event:TimerEvent):void {
            // A listener can close this connection or open another during dispatch.
            var currentTimer:Timer = _timer;
            for (var index:uint = 0; index < 32 && currentTimer == _timer; index++) {
                var item:Array = pollNative();
                if (item == null) {
                    return;
                }
                switch (item[0]) {
                    case 0:
                        _protocol = item[1];
                        dispatchEvent(new Event(Event.CONNECT));
                        break;
                    case 1:
                        dispatchEvent(new WebSocketEvent(WebSocketEvent.DATA, item[1], item[2]));
                        break;
                    case 2:
                        stopPolling();
                        _closeReason = item[1];
                        dispatchEvent(new Event(Event.CLOSE));
                        return;
                    case 3:
                        stopPolling();
                        dispatchEvent(new IOErrorEvent(IOErrorEvent.IO_ERROR, false, false, item[1], 2031));
                        return;
                    case 4:
                        stopPolling();
                        dispatchEvent(new SecurityErrorEvent(SecurityErrorEvent.SECURITY_ERROR, false, false, item[1]));
                        return;
                    case 5:
                        stopPolling();
                        dispatchEvent(new SecurityErrorEvent(SecurityErrorEvent.CERTIFICATE_ERROR, false, false, item[1]));
                        return;
                }
            }
        }
    }
}
