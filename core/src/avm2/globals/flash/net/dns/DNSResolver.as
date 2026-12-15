package flash.net.dns {
    import flash.events.EventDispatcher;

    [API("668")]
    public class DNSResolver extends EventDispatcher {
        // Network connections still use the host OS resolver. This API exposes
        // raw DNS records, which the navigator backend does not supply.
        public static function get isSupported():Boolean { return false; }

        public function lookup(host:String, recordType:Class):void {
            throw new Error("DNS record lookup is unavailable in this runtime.");
        }
    }
}
