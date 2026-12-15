package flash.events {
    [API("668")]
    public class DNSResolverEvent extends Event {
        public static const LOOKUP:String = "lookup";
        private var _host:String;
        private var _resourceRecords:Array;

        public function DNSResolverEvent(type:String, bubbles:Boolean = false,
                                         cancelable:Boolean = false, host:String = null,
                                         resourceRecords:Array = null) {
            super(type, bubbles, cancelable);
            _host = host;
            _resourceRecords = resourceRecords;
        }

        public function get host():String { return _host; }
        public function get resourceRecords():Array { return _resourceRecords; }

        override public function clone():Event {
            return new DNSResolverEvent(type, bubbles, cancelable, _host, _resourceRecords);
        }
    }
}
