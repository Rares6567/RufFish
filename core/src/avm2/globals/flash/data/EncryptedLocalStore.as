package flash.data {
    import flash.utils.ByteArray;

    [API("661")]
    public final class EncryptedLocalStore {
        public static function get isSupported():Boolean { return false; }

        public static function getItem(name:String):ByteArray { throw unavailable(); }
        public static function setItem(name:String, data:ByteArray, stronglyBound:Boolean = false):void { throw unavailable(); }
        public static function removeItem(name:String):void { throw unavailable(); }
        public static function reset():void { throw unavailable(); }

        private static function unavailable():Error {
            return new Error("Encrypted local storage is unavailable in this runtime.");
        }
    }
}
