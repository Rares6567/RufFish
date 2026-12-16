package flash.data {
    import flash.utils.ByteArray;

    [API("661")]
    public final class EncryptedLocalStore {
        public static native function get isSupported():Boolean;
        public static native function getItem(name:String):ByteArray;
        public static native function setItem(name:String, data:ByteArray, stronglyBound:Boolean = false):void;
        public static native function removeItem(name:String):void;
        public static native function reset():void;
    }
}
