package flash.events {
    import flash.utils.ByteArray;

    [API("729")]
    public class WebSocketEvent extends Event {
        public static const DATA:String = "websocketData";
        private var _format:uint;
        private var _data:ByteArray;

        public function WebSocketEvent(type:String, format:uint, data:ByteArray) {
            super(type);
            _format = format;
            _data = data;
        }

        public function get data():ByteArray { return _data; }
        public function get format():uint { return _format; }
        public function get stringData():String {
            return _format == 1 && _data != null ? _data.toString() : null;
        }

        override public function clone():Event {
            return new WebSocketEvent(type, _format, _data);
        }
    }
}
