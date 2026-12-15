package flash.events {
    public class SecurityErrorEvent extends ErrorEvent {
        public static const SECURITY_ERROR:String = "securityError";
        [API("729")]
        public static const CERTIFICATE_ERROR:String = "certificateError";

        public function SecurityErrorEvent(
            type:String,
            bubbles:Boolean = false,
            cancelable:Boolean = false,
            text:String = "",
            id:int = 0
        ) {
            super(type, bubbles, cancelable, text, id);
        }

        override public function clone():Event {
            return new SecurityErrorEvent(
                this.type,
                this.bubbles,
                this.cancelable,
                this.text,
                this.errorID
            );
        }

        override public function toString():String {
            return this.formatToString(
                "SecurityErrorEvent",
                "type",
                "bubbles",
                "cancelable",
                "eventPhase",
                "text"
            );
        }
    }
}
