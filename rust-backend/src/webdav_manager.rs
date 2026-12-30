//! A control-plane health row is not an aggregation of managed data planes.
use serde_json::{Value,json};

pub fn management_row(snapshot:&Value, control_enabled:bool, adapter_ready:bool)->Value{
    let catalog_ready=snapshot.get("error").is_some_and(Value::is_null)
        && snapshot.get("at").and_then(Value::as_u64).is_some_and(|at|at>0)
        && snapshot.get("services").is_some_and(Value::is_array);
    let (status,label,detail)=if !catalog_ready {
        ("unknown","管理状态未确认","Service catalog has not been read successfully.")
    }else if control_enabled&&!adapter_ready {
        ("degraded","管理接口异常","Management adapter is unavailable.")
    }else if control_enabled{
        ("healthy","管理正常","Management interface is available; each WebDAV endpoint has its own state.")
    }else{
        ("healthy","只读管理","Service catalog is readable; control is disabled in this mode.")
    };
    json!({"id":"webdav-manager","name":"WebDAV 管理","status":status,"label":label,"detail":detail})
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn mount_state_never_changes_manager_health(){
        for states in [vec![],vec!["stopped"],vec!["offline","offline"],vec!["healthy","degraded"],vec!["healthy","healthy"]]{
            let services=states.iter().enumerate().map(|(i,status)|json!({"id":format!("webdav-{i}"),"status":status})).collect::<Vec<_>>();
            let snapshot=json!({"at":1,"error":null,"services":services});
            assert_eq!(management_row(&snapshot,true,true)["status"],"healthy");
            assert_eq!(management_row(&snapshot,true,false)["status"],"degraded");
        }
    }
    #[test]
    fn actual_management_state_is_not_faked(){
        assert_eq!(management_row(&json!({"at":1,"error":"invalid config","services":[]}),true,true)["status"],"unknown");
        assert_eq!(management_row(&json!({"at":null,"services":[]}),true,true)["status"],"unknown");
        let ok=json!({"at":1,"error":null,"services":[]});
        assert_eq!(management_row(&ok,false,true)["label"],"只读管理");
    }
}
